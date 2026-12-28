//! Read-only audio jack diagnostics and reversible hardware channel gain (Windows).

use serde::Serialize;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub channel_db: Vec<f32>,
    pub muted: Option<bool>,
    pub hardware_volume: bool,
    pub jacks: Vec<JackInfo>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JackInfo {
    pub channel_mask: u32,
    pub connected: bool,
    pub presence_detection: bool,
}

#[cfg(windows)]
mod win {
    use super::{HardwareInfo, JackInfo};
    use windows::{
        core::Interface,
        Win32::{
            Media::{
                Audio::{
                    Endpoints::IAudioEndpointVolume, IDeviceTopology, IMMDevice, IPart,
                },
                KernelStreaming::{IKsJackDescription, IKsJackDescription2, KSJACK_DESCRIPTION},
            },
            System::Com::CLSCTX_ALL,
        },
    };

    fn err(e: windows::core::Error) -> String {
        e.to_string()
    }

    unsafe fn activate_part<T: Interface>(part: &IPart) -> Result<T, String> {
        let mut raw = std::ptr::null_mut();
        part.Activate(CLSCTX_ALL.0, &T::IID, Some(&mut raw))
            .map_err(err)?;
        Ok(T::from_raw(raw))
    }

    unsafe fn jacks(device: &IMMDevice) -> Result<Vec<JackInfo>, String> {
        let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).map_err(err)?;
        let part: IPart = topology
            .GetConnector(0)
            .map_err(err)?
            .GetConnectedTo()
            .map_err(err)?
            .cast()
            .map_err(err)?;
        let desc: IKsJackDescription = activate_part(&part)?;
        let desc2: Option<IKsJackDescription2> = activate_part(&part).ok();
        let mut result = Vec::new();
        for index in 0..desc.GetJackCount().map_err(err)? {
            let mut jack = KSJACK_DESCRIPTION::default();
            desc.GetJackDescription(index, &mut jack).map_err(err)?;
            let detection = desc2
                .as_ref()
                .and_then(|d| d.GetJackDescription2(index).ok())
                .is_some_and(|d| d.JackCapabilities & 1 != 0);
            result.push(JackInfo {
                channel_mask: jack.ChannelMapping,
                connected: jack.IsConnected.as_bool(),
                presence_detection: detection,
            });
        }
        Ok(result)
    }

    unsafe fn levels(volume: &IAudioEndpointVolume) -> Result<Vec<f32>, String> {
        (0..volume.GetChannelCount().map_err(err)?)
            .map(|c| volume.GetChannelVolumeLevel(c).map_err(err))
            .collect()
    }

    pub unsafe fn inspect(device: &IMMDevice) -> HardwareInfo {
        let mut info = HardwareInfo::default();
        match device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            Ok(volume) => {
                match levels(&volume) {
                    Ok(db) => info.channel_db = db,
                    Err(e) => info.warnings.push(e),
                }
                info.muted = volume.GetMute().ok().map(|m| m.as_bool());
                info.hardware_volume = volume
                    .QueryHardwareSupport()
                    .is_ok_and(|flags| flags & 1 != 0);
            }
            Err(e) => info.warnings.push(format!("Hardware gain unavailable: {e}")),
        }
        match jacks(device) {
            Ok(jacks) => info.jacks = jacks,
            Err(e) => info.warnings.push(format!("Jack detection unavailable: {e}")),
        }
        info
    }

    pub struct GainGuard {
        volume: IAudioEndpointVolume,
        pair: (usize, usize),
        previous: Vec<f32>,
        pending: bool,
    }

    impl GainGuard {
        pub unsafe fn apply(device: &IMMDevice, pair: (usize, usize)) -> Result<Self, String> {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(err)?;
            if volume.QueryHardwareSupport().map_err(err)? & 1 == 0 {
                return Err("No hardware volume control on this output.".into());
            }
            if volume.GetMute().map_err(err)?.as_bool() {
                return Err("Output is muted.".into());
            }
            let previous = levels(&volume)?;
            if pair.0 >= previous.len() || pair.1 >= previous.len() {
                return Err("Selected channels unavailable for hardware gain.".into());
            }
            let mut low = 0.0;
            let mut high = 0.0;
            let mut step = 0.0;
            volume
                .GetVolumeRange(&mut low, &mut high, &mut step)
                .map_err(err)?;
            if !high.is_finite() || high > 0.0 {
                return Err("Unexpected hardware gain range.".into());
            }
            let guard = Self {
                volume,
                pair,
                previous,
                pending: true,
            };
            for channel in [pair.0 as u32, pair.1 as u32] {
                guard
                    .volume
                    .SetChannelVolumeLevel(channel, high, std::ptr::null())
                    .map_err(err)?;
            }
            let actual = levels(&guard.volume)?;
            for (idx, prev) in guard.previous.iter().enumerate() {
                if idx != pair.0 && idx != pair.1 && (actual[idx] - prev).abs() > 0.01 {
                    return Err("Unselected hardware channel changed; canceled.".into());
                }
            }
            Ok(guard)
        }

        pub fn restore(&mut self) -> Result<(), String> {
            if !self.pending {
                return Ok(());
            }
            let mut failures = Vec::new();
            unsafe {
                for channel in [self.pair.0, self.pair.1] {
                    if let Err(e) = self.volume.SetChannelVolumeLevel(
                        channel as u32,
                        self.previous[channel],
                        std::ptr::null(),
                    ) {
                        failures.push(e.to_string());
                    }
                }
            }
            if failures.is_empty() {
                self.pending = false;
                Ok(())
            } else {
                Err(format!("Gain restore failed: {}", failures.join("; ")))
            }
        }
    }

    impl Drop for GainGuard {
        fn drop(&mut self) {
            let _ = self.restore();
        }
    }
}

#[cfg(windows)]
pub use win::{inspect, GainGuard};
