//! Audio output engine with explicit arming safety gate and dynamic channel-pair routing.
//! Audio remains disarmed on every launch, and the output device is held open only during playback.

use crate::isleit;
use crate::wasapi;
use crate::waveform::{self, Encoded, MAX_RUN_SECONDS};
use serde::{Deserialize, Serialize};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub sample_rate: u32,
    pub fast_rate: Option<u32>,
    pub channels: u16,
    pub format: String,
    pub issue: Option<String>,
    pub supported_ports: Vec<OutputPort>,
    pub hardware: crate::hardware::HardwareInfo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputPort {
    #[default]
    Front,
    Rear,
    Center,
    Side,
}

impl OutputPort {
    pub fn parse(port: &str) -> Result<Self, String> {
        match port {
            "Front" | "Green" => Ok(Self::Front),
            "Rear" | "Black" => Ok(Self::Rear),
            "Center" | "Orange" => Ok(Self::Center),
            "Side" | "Blue" => Ok(Self::Side),
            "Pink" => Err("Microphone jack is input-only.".into()),
            _ => Err(format!("Unsupported output port: {port}")),
        }
    }

    pub fn channels(self) -> (usize, usize) {
        match self {
            Self::Front => (0, 1),
            Self::Center => (2, 3),
            Self::Rear => (4, 5),
            Self::Side => (6, 7),
        }
    }

    pub fn min_channels(self) -> u16 {
        match self {
            Self::Front => 2,
            Self::Center | Self::Rear => 6,
            Self::Side => 8,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum Drive {
    #[default]
    Opposite,
    LeftOnly,
    RightOnly,
}

impl Drive {
    pub fn parse(drive: &str) -> Result<Self, String> {
        match drive {
            "Opposite" => Ok(Self::Opposite),
            "LeftOnly" => Ok(Self::LeftOnly),
            "RightOnly" => Ok(Self::RightOnly),
            _ => Err("Unknown drive mode.".into()),
        }
    }
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioStatus {
    pub output: Option<AudioOutput>,
    pub port: OutputPort,
    pub drive: Drive,
    pub stream_open: bool,
    pub hardware_gain_active: bool,
    pub nonzero_per_channel: Vec<u64>,
    pub armed: bool,
    pub playing: bool,
    pub repeating: bool,
    pub completed_bursts: u32,
    pub callback_frames: u64,
    pub nonzero_samples: u64,
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transmission {
    pub code: String,
    pub protocol: String,
    pub carrier_khz: f32,
    pub gap_ms: u16,
    pub repeat: bool,
    pub max_duration_sec: u16,
    pub level: f32,
    #[serde(default)]
    pub full_hardware_gain: bool,
    #[serde(default)]
    pub single_led: bool,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Default)]
pub struct Playback {
    pub status: AudioStatus,
    first: Vec<f32>,
    repeated: Vec<f32>,
    cursor: usize,
    hold_frame: bool,
    deadline: Option<Instant>,
}

impl Playback {
    pub fn stop(&mut self) {
        self.status.playing = false;
        self.status.repeating = false;
        self.deadline = None;
    }

    fn load(&mut self, encoded: Encoded, repeat: bool, duration: u16) {
        self.first = encoded.first;
        self.repeated = encoded.repeated;
        self.cursor = 0;
        self.hold_frame = false;
        self.status.completed_bursts = 0;
        self.status.playing = true;
        self.status.repeating = repeat;
        self.deadline = Some(Instant::now() + Duration::from_secs(duration as u64));
    }

    fn next(&mut self) -> f32 {
        if !self.status.playing {
            return 0.0;
        }
        let samples = if self.hold_frame {
            &self.repeated
        } else {
            &self.first
        };
        if self.cursor >= samples.len() {
            self.status.completed_bursts += 1;
            if !self.status.repeating {
                self.stop();
                return 0.0;
            }
            self.hold_frame = true;
            self.cursor = 0;
        }
        let samples = if self.hold_frame {
            &self.repeated
        } else {
            &self.first
        };
        let sample = samples[self.cursor];
        self.cursor += 1;
        sample
    }
}

pub fn fill_interleaved<T: cpal::SizedSample + cpal::FromSample<f32>>(
    data: &mut [T],
    channels: usize,
    shared: &Mutex<Playback>,
) {
    data.fill(T::from_sample(0.0));
    if channels < 2 {
        return;
    }
    let Ok(mut playback) = shared.try_lock() else {
        return;
    };
    playback.status.callback_frames += data.len() as u64 / channels as u64;
    if playback.status.nonzero_per_channel.len() < channels {
        playback.status.nonzero_per_channel.resize(channels, 0);
    }
    if playback
        .deadline
        .is_some_and(|deadline| Instant::now() >= deadline)
    {
        playback.stop();
    }
    if !playback.status.armed {
        return;
    }
    let (left, right) = playback.status.port.channels();
    if left >= channels || right >= channels {
        playback.stop();
        return;
    }
    let drive = playback.status.drive;
    for frame in data.chunks_exact_mut(channels) {
        let sample = playback.next();
        if drive != Drive::RightOnly {
            frame[left] = T::from_sample(sample);
        }
        if drive != Drive::LeftOnly {
            frame[right] = T::from_sample(-sample);
        }
        for ch in [left, right] {
            if frame[ch] != T::from_sample(0.0) {
                playback.status.nonzero_samples += 1;
                playback.status.nonzero_per_channel[ch] += 1;
            }
        }
    }
}

type Reply<T> = mpsc::Sender<Result<T, String>>;

enum Message {
    List(Reply<Vec<AudioOutput>>),
    Select(String, String, Reply<AudioStatus>),
    Arm(bool, Reply<AudioStatus>),
    Send(Transmission, Reply<AudioStatus>),
    Probe(f32, f32, bool, Drive, u32, bool, Reply<AudioStatus>),
    Stop(Reply<AudioStatus>),
    Status(Reply<AudioStatus>),
}

pub struct IrEngine {
    sender: Mutex<mpsc::Sender<Message>>,
}

impl Default for IrEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl IrEngine {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("infraredit-audio".into())
            .spawn(move || worker(receiver))
            .expect("audio worker could not start");
        Self {
            sender: Mutex::new(sender),
        }
    }

    fn request<T>(&self, message: impl FnOnce(Reply<T>) -> Message) -> Result<T, String> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .lock()
            .map_err(|_| "Audio worker unavailable")?
            .send(message(reply))
            .map_err(|_| "Audio worker stopped")?;
        receiver
            .recv()
            .map_err(|_| "Audio worker stopped before replying".to_string())?
    }

    pub fn list(&self) -> Result<Vec<AudioOutput>, String> {
        self.request(Message::List)
    }

    pub fn select(&self, name: String, port: String) -> Result<AudioStatus, String> {
        self.request(|reply| Message::Select(name, port, reply))
    }

    pub fn arm(&self, armed: bool) -> Result<AudioStatus, String> {
        self.request(|reply| Message::Arm(armed, reply))
    }

    pub fn transmit(&self, request: Transmission) -> Result<AudioStatus, String> {
        self.request(|reply| Message::Send(request, reply))
    }

    pub fn probe(
        &self,
        carrier: f32,
        level: f32,
        gain: bool,
        drive: Drive,
        mark_ms: u32,
        single_led: bool,
    ) -> Result<AudioStatus, String> {
        self.request(|reply| Message::Probe(carrier, level, gain, drive, mark_ms, single_led, reply))
    }

    pub fn stop(&self) -> Result<AudioStatus, String> {
        self.request(Message::Stop)
    }

    pub fn status(&self) -> Result<AudioStatus, String> {
        self.request(Message::Status)
    }
}

fn snapshot(shared: &Mutex<Playback>) -> Result<AudioStatus, String> {
    shared
        .lock()
        .map(|p| p.status.clone())
        .map_err(|_| "Audio state unavailable".into())
}

fn close(stream: &mut Option<wasapi::Stream>, shared: &Mutex<Playback>) -> Result<(), String> {
    let result = match stream.take() {
        Some(mut active) => active.stop_and_restore(),
        None => Ok(()),
    };
    if let Ok(mut state) = shared.lock() {
        state.stop();
        state.status.stream_open = false;
        state.status.hardware_gain_active = false;
        if let Err(error) = &result {
            state.status.error = Some(error.clone());
            state.status.armed = false;
        }
    }
    result
}

fn rate_for(output: &AudioOutput, single_led: bool) -> Result<u32, String> {
    if !single_led {
        return Ok(output.sample_rate);
    }
    output
        .fast_rate
        .ok_or_else(|| "Single-LED mode requires a 96 kHz or 192 kHz output.".to_string())
}

struct StartOptions {
    repeat: bool,
    duration: u16,
    full_gain: bool,
    drive: Drive,
    rate: u32,
}

fn begin(
    encoded: Encoded,
    opts: StartOptions,
    shared: &Arc<Mutex<Playback>>,
    stream: &mut Option<wasapi::Stream>,
) -> Result<AudioStatus, String> {
    let (info, pair) = {
        let mut state = shared.lock().map_err(|_| "Audio state unavailable")?;
        if !state.status.armed {
            return Err("Output is disarmed.".into());
        }
        let info = state
            .status
            .output
            .clone()
            .ok_or("Select an audio output first.")?;
        let pair = state.status.port.channels();
        state.load(encoded, opts.repeat, opts.duration);
        state.status.drive = opts.drive;
        state.status.stream_open = true;
        state.status.hardware_gain_active = opts.full_gain;
        state.status.error = None;
        (info, pair)
    };
    match wasapi::Stream::open(&info, pair, opts.full_gain, opts.rate, shared.clone()) {
        Ok(opened) => {
            *stream = Some(opened);
            snapshot(shared)
        }
        Err(err) => {
            if let Ok(mut state) = shared.lock() {
                state.stop();
                state.status.stream_open = false;
                state.status.hardware_gain_active = false;
                state.status.error = Some(err.clone());
            }
            Err(err)
        }
    }
}

fn worker(receiver: mpsc::Receiver<Message>) {
    let com = wasapi::Com::new();
    let shared = Arc::new(Mutex::new(Playback::default()));
    let mut stream: Option<wasapi::Stream> = None;

    loop {
        let message = match receiver.recv_timeout(Duration::from_millis(2)) {
            Ok(message) => Some(message),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(message) = message {
            match message {
                Message::List(reply) => {
                    let _ = reply.send(com.as_ref().map_err(Clone::clone).and_then(|_| wasapi::outputs()));
                }
                Message::Select(name, port, reply) => {
                    if let Err(error) = close(&mut stream, &shared) {
                        let _ = reply.send(Err(error));
                        continue;
                    }
                    if let Ok(mut state) = shared.lock() {
                        *state = Playback::default();
                    }
                    let result: Result<AudioStatus, String> = (|| {
                        com.as_ref().map_err(Clone::clone)?;
                        let port = OutputPort::parse(&port)?;
                        let info = wasapi::select(&name)?;
                        let actual_port = if info.channels >= port.min_channels() {
                            port
                        } else {
                            OutputPort::Front
                        };
                        let mut state = shared.lock().map_err(|_| "Audio state unavailable")?;
                        state.status.nonzero_per_channel = vec![0; info.channels as usize];
                        state.status.output = Some(info);
                        state.status.port = actual_port;
                        Ok(state.status.clone())
                    })();
                    if let Err(error) = &result {
                        if let Ok(mut state) = shared.lock() {
                            state.status.error = Some(error.clone());
                        }
                    }
                    let _ = reply.send(result);
                }
                Message::Arm(armed, reply) => {
                    if let Err(error) = close(&mut stream, &shared) {
                        let _ = reply.send(Err(error));
                        continue;
                    }
                    let result: Result<AudioStatus, String> = (|| {
                        let mut state = shared.lock().map_err(|_| "Audio state unavailable")?;
                        state.status.armed = false;
                        if armed {
                            if state.status.output.is_none() {
                                return Err("Select an audio output first.".into());
                            }
                            if let Some(error) = &state.status.error {
                                return Err(format!("Reselect output: {error}"));
                            }
                            state.status.armed = true;
                        }
                        Ok(state.status.clone())
                    })();
                    let _ = reply.send(result);
                }
                Message::Send(request, reply) => {
                    if let Err(error) = close(&mut stream, &shared) {
                        let _ = reply.send(Err(error));
                        continue;
                    }
                    let result: Result<AudioStatus, String> = (|| {
                        let status = snapshot(&shared)?;
                        if !status.armed {
                            return Err("Output is disarmed.".into());
                        }
                        let rate = rate_for(
                            status.output.as_ref().ok_or("No output selected.")?,
                            request.single_led,
                        )?;
                        if request.repeat && request.protocol == "Panasonic A75C2454" {
                            return Err("Panasonic A75C2454 is single-shot only.".into());
                        }
                        let encoded = waveform::encode_for(
                            &request.code,
                            &request.protocol,
                            request.carrier_khz,
                            rate,
                            request.gap_ms,
                            request.level,
                            request.single_led,
                        )?;
                        let duration = if request.max_duration_sec == 0 {
                            MAX_RUN_SECONDS
                        } else {
                            request.max_duration_sec.min(MAX_RUN_SECONDS)
                        };
                        let st = begin(
                            encoded,
                            StartOptions {
                                repeat: request.repeat,
                                duration,
                                full_gain: request.full_hardware_gain,
                                drive: Drive::Opposite,
                                rate,
                            },
                            &shared,
                            &mut stream,
                        )?;
                        if let Some(label) = &request.label {
                            let verb = if request.repeat {
                                "Repeating IR"
                            } else {
                                "IR Sent"
                            };
                            isleit::send_toast(verb, label);
                        }
                        Ok(st)
                    })();
                    let _ = reply.send(result);
                }
                Message::Probe(carrier, level, full_gain, drive, mark_ms, single_led, reply) => {
                    if let Err(error) = close(&mut stream, &shared) {
                        let _ = reply.send(Err(error));
                        continue;
                    }
                    let result: Result<AudioStatus, String> = (|| {
                        let status = snapshot(&shared)?;
                        if !status.armed {
                            return Err("Output is disarmed.".into());
                        }
                        let rate = rate_for(
                            status.output.as_ref().ok_or("No output selected.")?,
                            single_led,
                        )?;
                        let encoded = waveform::probe(carrier, rate, level, mark_ms, single_led)?;
                        begin(
                            encoded,
                            StartOptions {
                                repeat: false,
                                duration: 2,
                                full_gain,
                                drive,
                                rate,
                            },
                            &shared,
                            &mut stream,
                        )
                    })();
                    let _ = reply.send(result);
                }
                Message::Stop(reply) => {
                    let result = close(&mut stream, &shared).and_then(|_| snapshot(&shared));
                    let _ = reply.send(result);
                }
                Message::Status(reply) => {
                    let _ = reply.send(snapshot(&shared));
                }
            }
        }
        if let Some(active) = stream.as_ref() {
            match active.pump(&shared) {
                Ok(true) => {
                    let _ = close(&mut stream, &shared);
                }
                Err(error) => {
                    let restoration = close(&mut stream, &shared);
                    if let Ok(mut state) = shared.lock() {
                        state.status.armed = false;
                        state.status.error = Some(match restoration {
                            Err(restore) => format!("{error}; {restore}"),
                            Ok(()) => error,
                        });
                    }
                }
                Ok(false) => (),
            }
        }
    }
    let _ = close(&mut stream, &shared);
    drop(com);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(port: OutputPort, repeat: bool) -> Mutex<Playback> {
        let mut state = Playback::default();
        state.status.armed = true;
        state.status.port = port;
        state.load(
            Encoded {
                first: vec![0.1, 0.2],
                repeated: vec![0.3, 0.0],
            },
            repeat,
            1,
        );
        Mutex::new(state)
    }

    #[test]
    fn front_stereo_channel_packing_and_one_shot_stop() {
        let state = fixture(OutputPort::Front, false);
        let mut out = [9.0_f32; 8];
        fill_interleaved(&mut out, 2, &state);
        assert_eq!(out, [0.1, -0.1, 0.2, -0.2, 0.0, 0.0, 0.0, 0.0]);
        assert!(!state.lock().unwrap().status.playing);
        assert_eq!(state.lock().unwrap().status.completed_bursts, 1);
    }

    #[test]
    fn rear_6ch_keeps_front_and_center_silent() {
        let state = fixture(OutputPort::Rear, false);
        let mut out = [9.0_f32; 12];
        fill_interleaved(&mut out, 6, &state);
        assert_eq!(
            out,
            [0.0, 0.0, 0.0, 0.0, 0.1, -0.1, 0.0, 0.0, 0.0, 0.0, 0.2, -0.2]
        );
    }

    #[test]
    fn center_6ch_and_side_8ch_route_exact_channel_pairs() {
        let center = fixture(OutputPort::Center, false);
        let mut out6 = [0.0_f32; 12];
        fill_interleaved(&mut out6, 6, &center);
        assert_eq!(
            out6,
            [0.0, 0.0, 0.1, -0.1, 0.0, 0.0, 0.0, 0.0, 0.2, -0.2, 0.0, 0.0]
        );

        let side = fixture(OutputPort::Side, false);
        let mut out8 = [0.0_f32; 8];
        fill_interleaved(&mut out8, 8, &side);
        assert_eq!(out8, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, -0.1]);
    }

    #[test]
    fn repeat_uses_hold_frame_and_stop_silences_it() {
        let state = fixture(OutputPort::Rear, true);
        let mut out = [0.0_f32; 36];
        fill_interleaved(&mut out, 6, &state);
        let rear: Vec<f32> = out
            .chunks_exact(6)
            .map(|frame| {
                assert_eq!(&frame[..4], &[0.0; 4]);
                frame[4]
            })
            .collect();
        assert_eq!(rear, [0.1, 0.2, 0.3, 0.0, 0.3, 0.0]);
        state.lock().unwrap().stop();
        fill_interleaved(&mut out, 6, &state);
        assert_eq!(out, [0.0; 36]);
    }

    #[test]
    fn disarming_and_native_deadline_enforce_silence() {
        let state = fixture(OutputPort::Front, true);
        state.lock().unwrap().status.armed = false;
        let mut out = [1.0_f32; 8];
        fill_interleaved(&mut out, 2, &state);
        assert_eq!(out, [0.0; 8]);
        {
            let mut s = state.lock().unwrap();
            s.status.armed = true;
            s.deadline = Some(Instant::now() - Duration::from_secs(1));
        }
        fill_interleaved(&mut out, 2, &state);
        assert_eq!(out, [0.0; 8]);
        assert!(!state.lock().unwrap().status.playing);
    }

    #[test]
    fn legacy_port_aliases_and_input_rejection() {
        assert_eq!(OutputPort::parse("Black").unwrap(), OutputPort::Rear);
        assert_eq!(OutputPort::parse("Orange").unwrap(), OutputPort::Center);
        assert_eq!(OutputPort::parse("Blue").unwrap(), OutputPort::Side);
        assert_eq!(OutputPort::parse("Front").unwrap(), OutputPort::Front);
        assert!(OutputPort::parse("Pink").is_err());
        assert!(OutputPort::parse("").is_err());
    }

    #[test]
    fn wiring_test_drives_single_channel_only() {
        for (drive, expected) in [
            (Drive::LeftOnly, [0.1, 0.0]),
            (Drive::RightOnly, [0.0, -0.1]),
        ] {
            let state = fixture(OutputPort::Front, false);
            state.lock().unwrap().status.drive = drive;
            let mut out = [0.0_f32; 2];
            fill_interleaved(&mut out, 2, &state);
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn unsigned_silence_is_midpoint_not_dc_minimum() {
        let state = Mutex::new(Playback::default());
        let mut out = [0_u16; 12];
        fill_interleaved(&mut out, 6, &state);
        assert_eq!(out, [32768; 12]);
    }
}
