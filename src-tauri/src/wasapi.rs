//! Cross-platform audio output enumeration and streaming.
//!
//! - Windows: enumerates active WASAPI render devices with hardware/jack diagnostics,
//!   opens WASAPI Exclusive PCM16 when supported (bypassing OS mixer DSP), and falls
//!   back cleanly to CPAL output streaming for shared/USB/virtual devices.
//! - macOS & Linux: enumerates and streams directly via CPAL (CoreAudio / ALSA).

use crate::audio::{fill_interleaved, OutputPort, Playback};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

pub fn supported_ports_for(channels: u16) -> Vec<OutputPort> {
    let mut ports = Vec::new();
    if channels >= 2 {
        ports.push(OutputPort::Front);
    }
    if channels >= 6 {
        ports.push(OutputPort::Rear);
        ports.push(OutputPort::Center);
    }
    if channels >= 8 {
        ports.push(OutputPort::Side);
    }
    ports
}

fn cpal_open_stream(
    device_name: &str,
    target_rate: u32,
    min_channels: usize,
    shared: Arc<Mutex<Playback>>,
) -> Result<(cpal::Stream, usize), String> {
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .map_err(|e| format!("Audio enumeration failed: {e}"))?
        .find(|d| d.name().is_ok_and(|n| n == device_name))
        .ok_or_else(|| format!("Output '{device_name}' is unavailable."))?;

    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("Could not read output format: {e}"))?;

    let chosen = device
        .supported_output_configs()
        .ok()
        .and_then(|configs| {
            let list: Vec<_> = configs.collect();
            let pick = |req_ch: u16| {
                list.iter().find_map(|range| {
                    if range.channels() >= req_ch
                        && range.min_sample_rate().0 <= target_rate
                        && range.max_sample_rate().0 >= target_rate
                        && matches!(
                            range.sample_format(),
                            cpal::SampleFormat::F32 | cpal::SampleFormat::I16
                        )
                    {
                        Some(range.with_sample_rate(cpal::SampleRate(target_rate)))
                    } else {
                        None
                    }
                })
            };
            pick(min_channels as u16).or_else(|| pick(2))
        })
        .unwrap_or(default_cfg);

    let channels = chosen.channels() as usize;
    let config: cpal::StreamConfig = chosen.clone().into();
    let err_shared = shared.clone();
    let err_fn = move |e: cpal::StreamError| {
        if let Ok(mut state) = err_shared.lock() {
            state.status.error = Some(format!("Audio stream error: {e}"));
            state.stop();
        }
    };

    let stream = match chosen.sample_format() {
        cpal::SampleFormat::F32 => {
            let shared = shared.clone();
            device.build_output_stream(
                &config,
                move |out: &mut [f32], _| fill_interleaved(out, channels, &shared),
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::I16 => {
            let shared = shared.clone();
            device.build_output_stream(
                &config,
                move |out: &mut [i16], _| fill_interleaved(out, channels, &shared),
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let shared = shared.clone();
            device.build_output_stream(
                &config,
                move |out: &mut [u16], _| fill_interleaved(out, channels, &shared),
                err_fn,
                None,
            )
        }
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    }
    .map_err(|e| format!("Could not open audio stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Could not start audio stream: {e}"))?;
    Ok((stream, channels))
}

#[cfg(windows)]
mod platform {
    use super::{cpal_open_stream, supported_ports_for};
    use crate::audio::{fill_interleaved, AudioOutput, Playback};
    use crate::hardware;
    use cpal::traits::{DeviceTrait, HostTrait};
    use std::sync::{Arc, Mutex};
    use windows::{
        core::{GUID, PCWSTR, PWSTR},
        Win32::{
            Media::Audio::*,
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                StructuredStorage::PropVariantToStringAlloc, CLSCTX_ALL, COINIT_MULTITHREADED,
                STGM_READ,
            },
            UI::Shell::PropertiesSystem::PROPERTYKEY,
        },
    };

    const PCM_SUBFORMAT: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

    fn error(e: windows::core::Error) -> String {
        e.to_string()
    }

    pub struct Com;
    impl Com {
        pub fn new() -> Result<Self, String> {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED)
                    .ok()
                    .map_err(error)?;
            }
            Ok(Self)
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    unsafe fn text(value: PWSTR) -> String {
        let result = value.to_string().unwrap_or_default();
        CoTaskMemFree(Some(value.0.cast()));
        result
    }

    unsafe fn enumerator() -> Result<IMMDeviceEnumerator, String> {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(error)
    }

    unsafe fn property(device: &IMMDevice, guid: GUID, pid: u32) -> Result<String, String> {
        let store = device.OpenPropertyStore(STGM_READ).map_err(error)?;
        let value = store
            .GetValue(&PROPERTYKEY { fmtid: guid, pid })
            .map_err(error)?;
        Ok(text(PropVariantToStringAlloc(&value).map_err(error)?))
    }

    fn channel_mask(channels: u16) -> u32 {
        match channels {
            8 => 0x063f, // FL FR FC LFE BL BR SL SR
            6 => 0x003f, // FL FR FC LFE BL BR
            _ => 0x0003, // FL FR
        }
    }

    fn pcm16_format(channels: u16, rate: u32) -> WAVEFORMATEXTENSIBLE {
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: 0xfffe,
                nChannels: channels,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * channels as u32 * 2,
                nBlockAlign: channels * 2,
                wBitsPerSample: 16,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: 16,
            },
            dwChannelMask: channel_mask(channels),
            SubFormat: PCM_SUBFORMAT,
        }
    }

    unsafe fn supports_exclusive(client: &IAudioClient, channels: u16, rate: u32) -> bool {
        let fmt = pcm16_format(channels, rate);
        client
            .IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &fmt.Format, None)
            .0
            == 0
    }

    fn cpal_fallback_caps(name: &str) -> Option<(u32, u16, Option<u32>)> {
        let host = cpal::default_host();
        let dev = host
            .output_devices()
            .ok()?
            .find(|d| d.name().is_ok_and(|n| n == name))?;
        let def = dev.default_output_config().ok()?;
        let rate = def.sample_rate().0;
        let channels = def.channels();
        let fast = dev.supported_output_configs().ok().and_then(|configs| {
            configs
                .filter(|c| c.channels() >= 2 && c.max_sample_rate().0 >= 96_000)
                .map(|c| {
                    if c.max_sample_rate().0 >= 192_000 {
                        192_000
                    } else {
                        96_000
                    }
                })
                .max()
        });
        Some((rate, channels, fast))
    }

    unsafe fn describe(device: &IMMDevice) -> Result<AudioOutput, String> {
        let id = text(device.GetId().map_err(error)?);
        let name = property(
            device,
            GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            14,
        )
        .unwrap_or_else(|_| id.clone());
        let hw = hardware::inspect(device);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(error)?;

        // Probe highest exclusive channel layout at 48 kHz (8ch -> 6ch -> 2ch).
        let exclusive_channels = [8u16, 6, 2]
            .into_iter()
            .find(|&ch| supports_exclusive(&client, ch, 48_000));

        let (sample_rate, channels, fast_rate, format, issue) = if let Some(ch) = exclusive_channels
        {
            let fast = [192_000u32, 96_000]
                .into_iter()
                .find(|&r| supports_exclusive(&client, ch, r) || supports_exclusive(&client, 2, r));
            (48_000, ch, fast, "WASAPI Exclusive".into(), None)
        } else if let Some((rate, ch, fast)) = cpal_fallback_caps(&name) {
            let issue = if ch < 2 {
                Some("Stereo output required.".into())
            } else if rate < 44_100 {
                Some("44.1 kHz+ required.".into())
            } else {
                None
            };
            (rate, ch, fast, "Shared Audio".into(), issue)
        } else {
            (
                48_000,
                2,
                None,
                "Unavailable".into(),
                Some("No supported audio format.".into()),
            )
        };

        let supported_ports = supported_ports_for(channels);
        Ok(AudioOutput {
            id,
            name,
            sample_rate,
            fast_rate,
            channels,
            format,
            issue,
            supported_ports,
            hardware: hw,
        })
    }

    pub fn outputs() -> Result<Vec<AudioOutput>, String> {
        unsafe {
            let devices = enumerator()?
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .map_err(error)?;
            let mut result = Vec::new();
            for index in 0..devices.GetCount().map_err(error)? {
                if let Ok(info) = describe(&devices.Item(index).map_err(error)?) {
                    result.push(info);
                }
            }
            Ok(result)
        }
    }

    pub fn select(id_or_name: &str) -> Result<AudioOutput, String> {
        let rows = outputs()?;
        let mut matching = rows
            .into_iter()
            .filter(|row| row.id == id_or_name || row.name == id_or_name);
        let info = matching
            .next()
            .ok_or("Selected audio output is unavailable.")?;
        if matching.next().is_some() {
            return Err("Ambiguous audio output ID.".into());
        }
        if let Some(issue) = &info.issue {
            return Err(issue.clone());
        }
        Ok(info)
    }

    pub enum Stream {
        Wasapi {
            client: IAudioClient,
            render: IAudioRenderClient,
            frames: u32,
            channels: usize,
            gain: Option<hardware::GainGuard>,
        },
        Cpal {
            _stream: cpal::Stream,
        },
    }

    impl Stream {
        pub fn open(
            info: &AudioOutput,
            pair: (usize, usize),
            full_gain: bool,
            rate: u32,
            shared: Arc<Mutex<Playback>>,
        ) -> Result<Self, String> {
            let min_channels = (pair.0.max(pair.1) + 1) as u16;
            // Prefer WASAPI Exclusive when the endpoint supports it at the target channel count & rate.
            if let Ok(wasapi_stream) =
                Self::open_wasapi(info, pair, min_channels, full_gain, rate)
            {
                return Ok(wasapi_stream);
            }
            if full_gain {
                return Err("Max hardware gain requires exclusive mode on this output.".into());
            }
            let (stream, actual_ch) = cpal_open_stream(&info.name, rate, min_channels as usize, shared)?;
            if actual_ch < min_channels as usize {
                return Err(format!("Selected port needs {min_channels} channels."));
            }
            Ok(Self::Cpal { _stream: stream })
        }

        fn open_wasapi(
            info: &AudioOutput,
            pair: (usize, usize),
            min_channels: u16,
            full_gain: bool,
            rate: u32,
        ) -> Result<Self, String> {
            unsafe {
                let id: Vec<u16> = info.id.encode_utf16().chain(Some(0)).collect();
                let device = enumerator()?.GetDevice(PCWSTR(id.as_ptr())).map_err(error)?;
                let mut client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(error)?;

                // Choose channel count >= min_channels supported exclusively at `rate`.
                let channels = [info.channels, 8, 6, 2]
                    .into_iter()
                    .find(|&ch| ch >= min_channels && supports_exclusive(&client, ch, rate))
                    .ok_or("Exclusive mode unavailable for selected port/rate.")?;

                let fmt = pcm16_format(channels, rate);
                let mut period = 0_i64;
                client.GetDevicePeriod(Some(&mut period), None).map_err(error)?;
                let duration = period * 2;
                match client.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    0,
                    duration,
                    period,
                    &fmt.Format,
                    None,
                ) {
                    Ok(()) => (),
                    Err(e) if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
                        let frames = client.GetBufferSize().map_err(error)?;
                        let aligned =
                            (frames as i64 * 10_000_000 + rate as i64 / 2) / rate as i64;
                        client = device.Activate(CLSCTX_ALL, None).map_err(error)?;
                        client
                            .Initialize(
                                AUDCLNT_SHAREMODE_EXCLUSIVE,
                                0,
                                aligned,
                                aligned,
                                &fmt.Format,
                                None,
                            )
                            .map_err(error)?;
                    }
                    Err(e) => return Err(format!("Exclusive open failed: {e}")),
                }
                let frames = client.GetBufferSize().map_err(error)?;
                let render: IAudioRenderClient = client.GetService().map_err(error)?;
                let gain = if full_gain {
                    Some(hardware::GainGuard::apply(&device, pair)?)
                } else {
                    None
                };
                let _ = render.GetBuffer(frames).map_err(error)?;
                render
                    .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                    .map_err(error)?;
                client.Start().map_err(error)?;
                Ok(Self::Wasapi {
                    client,
                    render,
                    frames,
                    channels: channels as usize,
                    gain,
                })
            }
        }

        pub fn pump(&self, shared: &Mutex<Playback>) -> Result<bool, String> {
            match self {
                Self::Wasapi {
                    client,
                    render,
                    frames,
                    channels,
                    ..
                } => unsafe {
                    let playing = shared
                        .lock()
                        .map(|s| s.status.playing)
                        .unwrap_or(false);
                    let padding = client.GetCurrentPadding().map_err(error)?;
                    if playing {
                        let available = frames.saturating_sub(padding);
                        if available > 0 {
                            let data = render.GetBuffer(available).map_err(error)?;
                            let slice = std::slice::from_raw_parts_mut(
                                data.cast::<i16>(),
                                available as usize * *channels,
                            );
                            fill_interleaved(slice, *channels, shared);
                            render.ReleaseBuffer(available, 0).map_err(error)?;
                        }
                    }
                    let still_playing = shared
                        .lock()
                        .map(|s| s.status.playing)
                        .unwrap_or(false);
                    Ok(!still_playing && client.GetCurrentPadding().map_err(error)? == 0)
                },
                Self::Cpal { .. } => {
                    let still_playing = shared
                        .lock()
                        .map(|s| s.status.playing)
                        .unwrap_or(false);
                    Ok(!still_playing)
                }
            }
        }

        pub fn stop_and_restore(&mut self) -> Result<(), String> {
            match self {
                Self::Wasapi { client, gain, .. } => {
                    let stopped = unsafe {
                        client
                            .Stop()
                            .map_err(error)
                            .and_then(|_| client.Reset().map_err(error))
                    };
                    let restored = match gain.as_mut() {
                        Some(g) => g.restore(),
                        None => Ok(()),
                    };
                    restored.and(stopped)
                }
                Self::Cpal { .. } => Ok(()),
            }
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            let _ = self.stop_and_restore();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{cpal_open_stream, supported_ports_for};
    use crate::audio::{AudioOutput, Playback};
    use crate::hardware::HardwareInfo;
    use cpal::traits::{DeviceTrait, HostTrait};
    use std::sync::{Arc, Mutex};

    pub struct Com;
    impl Com {
        pub fn new() -> Result<Self, String> {
            Ok(Self)
        }
    }

    pub fn outputs() -> Result<Vec<AudioOutput>, String> {
        let host = cpal::default_host();
        let devices = host
            .output_devices()
            .map_err(|e| format!("Could not list audio outputs: {e}"))?;
        let mut result = Vec::new();
        for device in devices {
            let Ok(name) = device.name() else { continue };
            let Ok(def) = device.default_output_config() else {
                continue;
            };
            let rate = def.sample_rate().0;
            let channels = def.channels();
            let fast_rate = device.supported_output_configs().ok().and_then(|configs| {
                configs
                    .filter(|c| c.channels() >= 2 && c.max_sample_rate().0 >= 96_000)
                    .map(|c| {
                        if c.max_sample_rate().0 >= 192_000 {
                            192_000
                        } else {
                            96_000
                        }
                    })
                    .max()
            });
            let issue = if channels < 2 {
                Some("Stereo output required.".into())
            } else if rate < 44_100 {
                Some("44.1 kHz+ required.".into())
            } else {
                None
            };
            result.push(AudioOutput {
                id: name.clone(),
                name,
                sample_rate: rate,
                fast_rate,
                channels,
                format: "CPAL Audio".into(),
                issue,
                supported_ports: supported_ports_for(channels),
                hardware: HardwareInfo::default(),
            });
        }
        Ok(result)
    }

    pub fn select(id_or_name: &str) -> Result<AudioOutput, String> {
        let rows = outputs()?;
        let info = rows
            .into_iter()
            .find(|r| r.id == id_or_name || r.name == id_or_name)
            .ok_or("Selected audio output is unavailable.")?;
        if let Some(issue) = &info.issue {
            return Err(issue.clone());
        }
        Ok(info)
    }

    pub struct Stream {
        _stream: cpal::Stream,
    }

    impl Stream {
        pub fn open(
            info: &AudioOutput,
            pair: (usize, usize),
            _full_gain: bool,
            rate: u32,
            shared: Arc<Mutex<Playback>>,
        ) -> Result<Self, String> {
            let min_channels = pair.0.max(pair.1) + 1;
            let (stream, actual_ch) = cpal_open_stream(&info.name, rate, min_channels, shared)?;
            if actual_ch < min_channels {
                return Err(format!("Selected port needs {min_channels} channels."));
            }
            Ok(Self { _stream: stream })
        }

        pub fn pump(&self, shared: &Mutex<Playback>) -> Result<bool, String> {
            let still_playing = shared.lock().map(|s| s.status.playing).unwrap_or(false);
            Ok(!still_playing)
        }

        pub fn stop_and_restore(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
}

pub use platform::{outputs, select, Com, Stream};
