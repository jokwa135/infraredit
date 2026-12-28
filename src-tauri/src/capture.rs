//! Real microphone/line-in IR envelope capture and automatic multi-protocol decoder.
//!
//! Captures audio via CPAL, detects burst edges through mains hum and DC drift,
//! and automatically decodes NEC, Samsung, LG 28-bit, Sony SIRC (12/15/20-bit),
//! or Philips RC5 — falling back to exact measured RAW microsecond timings.
//! Never fabricates fallback codes.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const END_GAP_US: u64 = 30_000;
const MERGE_SPACE_US: u64 = 180;
const MIN_MARK_US: u64 = 150;
const MAX_DURATIONS: usize = 512;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureInput {
    pub name: String,
    pub is_default: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Captured {
    pub protocol: String,
    pub code: String,
    pub raw_code: String,
    pub pulses: usize,
    pub duration_ms: u32,
    pub strength: f32,
    pub sample_rate: u32,
    pub input: String,
    pub summary: String,
}

pub fn inputs() -> Result<Vec<CaptureInput>, String> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.name().ok());
    let devices = host
        .input_devices()
        .map_err(|e| format!("Could not list audio inputs: {e}"))?;
    Ok(devices
        .filter_map(|d| d.name().ok())
        .map(|name| CaptureInput {
            is_default: Some(&name) == default.as_ref(),
            name,
        })
        .collect())
}

fn record(input: Option<&str>, seconds: u32) -> Result<(Vec<Vec<f32>>, u32, String), String> {
    let host = cpal::default_host();
    let device = match input.filter(|name| !name.is_empty()) {
        Some(name) => host
            .input_devices()
            .map_err(|e| format!("Could not list audio inputs: {e}"))?
            .find(|d| d.name().is_ok_and(|n| n == name))
            .ok_or("Selected audio input is unavailable.")?,
        None => host
            .default_input_device()
            .ok_or("No audio input is available.")?,
    };
    let name = device.name().unwrap_or_default();
    let supported = device
        .default_input_config()
        .map_err(|e| format!("Could not read input format: {e}"))?;
    let config: cpal::StreamConfig = supported.clone().into();
    let channels = config.channels.max(1) as usize;
    let rate = config.sample_rate.0;
    let data = Arc::new(Mutex::new(Vec::<f32>::new()));
    let failed = Arc::new(Mutex::new(None::<String>));

    macro_rules! stream {
        ($t:ty, $convert:expr) => {{
            let (data, failed) = (data.clone(), failed.clone());
            device.build_input_stream(
                &config,
                move |input: &[$t], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut buffer) = data.lock() {
                        buffer.extend(input.iter().map($convert));
                    }
                },
                move |e| {
                    if let Ok(mut slot) = failed.lock() {
                        *slot = Some(e.to_string());
                    }
                },
                None,
            )
        }};
    }

    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => stream!(f32, |s: &f32| *s),
        cpal::SampleFormat::I16 => stream!(i16, |s: &i16| *s as f32 / 32768.0),
        cpal::SampleFormat::U16 => stream!(u16, |s: &u16| (*s as f32 - 32768.0) / 32768.0),
        cpal::SampleFormat::I32 => stream!(i32, |s: &i32| *s as f32 / 2_147_483_648.0),
        _ => return Err("Unsupported input audio format.".into()),
    }
    .map_err(|e| format!("Could not open audio input: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Could not start capture: {e}"))?;
    std::thread::sleep(Duration::from_secs(seconds as u64));
    drop(stream);

    if let Some(error) = failed.lock().ok().and_then(|mut slot| slot.take()) {
        return Err(format!("Capture failed: {error}"));
    }
    let interleaved = std::mem::take(&mut *data.lock().map_err(|_| "Capture buffer unavailable")?);
    let split = (0..channels)
        .map(|c| {
            interleaved
                .iter()
                .skip(c)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect();
    Ok((split, rate, name))
}

/// Extract alternating mark/space durations in microseconds (mark first) and SNR.
pub fn timings(samples: &[f32], rate: u32) -> Result<(Vec<u64>, f32), String> {
    const NO_SIGNAL: &str = "No IR signal detected.";
    let n = samples.len();
    if rate < 32_000 || n < rate as usize / 10 {
        return Err("Recording too short or sample rate too low.".into());
    }
    let mut edge = vec![0.0f32; n];
    for i in 2..n - 2 {
        edge[i] = samples[i + 2] - samples[i - 2];
    }
    let window = (rate as usize / 500) | 1;
    let half = window / 2;
    let mut prefix = vec![0.0f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + edge[i] as f64;
    }
    let flat: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            edge[i] - ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect();
    let mut magnitudes: Vec<f32> = flat.iter().map(|v| v.abs()).collect();
    magnitudes.sort_unstable_by(|a, b| a.total_cmp(b));
    let noise = magnitudes[n / 2] * 1.4826;
    let peak = magnitudes[n.saturating_sub(10)];
    if !(peak.is_finite() && peak > 0.0) || peak < noise * 8.0 {
        return Err(NO_SIGNAL.into());
    }
    let strength = if noise > 0.0 { peak / noise } else { f32::MAX };
    let threshold = peak * 0.35;

    let mut events: Vec<(usize, bool)> = Vec::new();
    let mut i = 0;
    while i < n {
        if flat[i].abs() > threshold {
            let rising = flat[i] > 0.0;
            let (mut best, mut j) = (i, i);
            while j < n && flat[j].abs() > threshold && (flat[j] > 0.0) == rising {
                if flat[j].abs() > flat[best].abs() {
                    best = j;
                }
                j += 1;
            }
            events.push((best, rising));
            i = j;
        } else {
            i += 1;
        }
    }
    let Some(&(_, mark_edge)) = events.first() else {
        return Err(NO_SIGNAL.into());
    };
    let us = |samples: usize| samples as u64 * 1_000_000 / rate as u64;
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (at, rising) in events {
        match start {
            None if rising == mark_edge => start = Some(at),
            Some(from) if rising != mark_edge => {
                marks.push((from, at));
                start = None;
            }
            _ => {}
        }
    }
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for (from, to) in marks {
        match joined.last_mut() {
            Some(last) if us(from - last.1) < MERGE_SPACE_US => last.1 = to,
            _ => joined.push((from, to)),
        }
    }
    joined.retain(|(from, to)| us(to - from) >= MIN_MARK_US);
    let mut durations = Vec::new();
    for (index, (from, to)) in joined.iter().enumerate() {
        if index > 0 {
            let space = us(from - joined[index - 1].1);
            if space > END_GAP_US {
                break;
            }
            durations.push(space);
        }
        durations.push(us(to - from));
    }
    if durations.len() < 11 {
        return Err("Signal too short to decode.".into());
    }
    if durations.len() > MAX_DURATIONS {
        return Err("Signal exceeds 512 durations.".into());
    }
    Ok((durations.iter().map(|d| (d + 5) / 10 * 10).collect(), strength))
}

fn near(actual: u64, expected: u64) -> bool {
    let tol = (expected * 30 / 100).max(160);
    actual.abs_diff(expected) <= tol
}

fn decode_pulse_distance(
    d: &[u64],
    header: (u64, u64),
    bit_mark: u64,
    one: u64,
    zero: u64,
    bits: usize,
) -> Option<u32> {
    if d.len() < 2 + bits * 2 + 1 {
        return None;
    }
    if !near(d[0], header.0) || !near(d[1], header.1) {
        return None;
    }
    let mut val: u32 = 0;
    for i in 0..bits {
        let mark = d[2 + i * 2];
        let space = d[3 + i * 2];
        if !near(mark, bit_mark) {
            return None;
        }
        if near(space, one) {
            val = (val << 1) | 1;
        } else if near(space, zero) {
            val <<= 1;
        } else {
            return None;
        }
    }
    if !near(d[2 + bits * 2], bit_mark) {
        return None;
    }
    Some(val)
}

fn decode_sony(d: &[u64]) -> Option<String> {
    if d.len() < 25 || !near(d[0], 2400) || !near(d[1], 600) {
        return None;
    }
    let mut bits = Vec::new();
    let mut i = 2;
    while i < d.len() && bits.len() < 20 {
        let mark = d[i];
        let bit = if near(mark, 1200) {
            1u32
        } else if near(mark, 600) {
            0u32
        } else {
            break;
        };
        bits.push(bit);
        if i + 1 < d.len() {
            let space = d[i + 1];
            if space > 5_000 {
                break;
            }
            if !near(space, 600) {
                return None;
            }
        }
        i += 2;
    }
    let width = match bits.len() {
        12 => 3,
        15 => 4,
        20 => 5,
        _ => return None,
    };
    let val = bits.iter().fold(0u32, |acc, &b| (acc << 1) | b);
    Some(format!("{val:0width$X}"))
}

fn decode_rc5(d: &[u64]) -> Option<String> {
    // Expand durations into 889 µs half-bits (prepend leading space of S1).
    let mut halves: Vec<bool> = vec![false];
    for (idx, &us) in d.iter().enumerate() {
        let mark = idx % 2 == 0;
        let count = if near(us, 889) {
            1
        } else if near(us, 1778) {
            2
        } else if !mark && us > 15_000 {
            break;
        } else {
            return None;
        };
        for _ in 0..count {
            halves.push(mark);
        }
    }
    // If the final bit was 0 (mark, space), its trailing space was absorbed into the end gap.
    if halves.len() == 27 {
        halves.push(false);
    }
    if halves.len() != 28 {
        return None;
    }
    let mut bits = Vec::with_capacity(14);
    for pair in halves.chunks_exact(2) {
        match (pair[0], pair[1]) {
            (false, true) => bits.push(1u32),
            (true, false) => bits.push(0u32),
            _ => return None,
        }
    }
    if bits[0] != 1 || bits[1] != 1 {
        return None;
    }
    // Strip S1, S2, Toggle; keep 5-bit address + 6-bit command.
    let val = bits[3..14].iter().fold(0u32, |acc, &b| (acc << 1) | b);
    Some(format!("{val:03X}"))
}

/// Automatically identifies NEC, Samsung, LG 28-bit, Sony SIRC, or RC5; otherwise returns RAW.
pub fn decode_protocol(durations: &[u64]) -> (String, String, String) {
    if let Some(val) = decode_pulse_distance(durations, (9000, 4500), 560, 1690, 560, 32) {
        let code = format!("{val:08X}");
        return ("NEC".into(), code.clone(), format!("NEC · {code}"));
    }
    if let Some(val) = decode_pulse_distance(durations, (4480, 4480), 560, 1680, 560, 32) {
        let code = format!("{val:08X}");
        return ("Samsung".into(), code.clone(), format!("Samsung · {code}"));
    }
    if let Some(val) = decode_pulse_distance(durations, (8500, 4250), 550, 1600, 550, 28) {
        let command = (val >> 4) & 0xFFFF;
        let checksum = (0..4).map(|n| (command >> (4 * n)) & 0xF).sum::<u32>() & 0xF;
        if checksum == val & 0xF {
            let code = format!("{val:07X}");
            return ("LG".into(), code.clone(), format!("LG · {code}"));
        }
    }
    if let Some(code) = decode_sony(durations) {
        return ("Sony SIRC".into(), code.clone(), format!("Sony SIRC · {code}"));
    }
    if let Some(code) = decode_rc5(durations) {
        return ("RC5".into(), code.clone(), format!("RC5 · {code}"));
    }
    let raw = durations
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    let pulses = durations.len() / 2 + 1;
    ("RAW".into(), raw, format!("RAW · {pulses} pulses"))
}

pub fn listen(input: Option<String>, seconds: u32) -> Result<Captured, String> {
    let (channels, rate, name) = record(input.as_deref(), seconds.clamp(2, 10))?;
    let mut best: Option<(Vec<u64>, f32)> = None;
    let mut last_error = String::from("No audio delivered.");
    for samples in &channels {
        match timings(samples, rate) {
            Ok(found) if best.as_ref().map_or(true, |b| found.1 > b.1) => best = Some(found),
            Ok(_) => {}
            Err(error) => last_error = error,
        }
    }
    let (durations, strength) = best.ok_or(last_error)?;
    let raw_code = durations
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    let (protocol, code, summary) = decode_protocol(&durations);
    Ok(Captured {
        protocol,
        code,
        raw_code,
        pulses: durations.len() / 2 + 1,
        duration_ms: (durations.iter().sum::<u64>() / 1000) as u32,
        strength,
        sample_rate: rate,
        input: name,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform;

    const RATE: u32 = 48_000;

    fn to_raw_durations(timings: &[(bool, u64)]) -> Vec<u64> {
        let mut out: Vec<u64> = timings.iter().map(|&(_, us)| us).collect();
        if out.len() % 2 == 0 {
            out.pop(); // drop trailing gap space so frame ends on a mark
        }
        out
    }

    fn render_envelope(durations: &[u64], amplitude: f32, carrier: bool) -> Vec<f32> {
        let lead = RATE as usize / 5;
        let total: u64 = durations.iter().sum();
        let n = lead * 2 + (total * RATE as u64 / 1_000_000) as usize;
        let mut level = vec![0.0f32; n];
        let mut at = 0u64;
        for (index, d) in durations.iter().enumerate() {
            if index % 2 == 0 {
                let a = lead + (at * RATE as u64 / 1_000_000) as usize;
                let b = lead + ((at + d) * RATE as u64 / 1_000_000) as usize;
                for (i, v) in level[a..b].iter_mut().enumerate() {
                    *v = if carrier {
                        0.5 + 0.5
                            * (std::f32::consts::TAU * 10_000.0 * i as f32 / RATE as f32).sin()
                    } else {
                        1.0
                    };
                }
            }
            at += d;
        }
        let mut seed = 12345u32;
        (0..n)
            .map(|i| {
                let smooth = if carrier {
                    level[i]
                } else {
                    (level[i.saturating_sub(1)] + level[i] + level[(i + 1).min(n - 1)]) / 3.0
                };
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 8) as f32 / 16_777_216.0 - 0.5;
                let t = i as f32 / RATE as f32;
                amplitude * smooth
                    + 0.05 * (std::f32::consts::TAU * 60.0 * t).sin()
                    + 0.02 * t
                    + 0.0004 * noise
            })
            .collect()
    }

    #[test]
    fn round_trip_encode_envelope_decode_all_five_protocols() {
        // 1. NEC standard & extended 16-bit
        for code in ["20DF10EF", "0202F50A"] {
            let (t, _) = waveform::nec_timings(code, 80_000).unwrap();
            let raw = to_raw_durations(&t);
            let (found, _) = timings(&render_envelope(&raw, 0.02, false), RATE).unwrap();
            let (proto, decoded, _) = decode_protocol(&found);
            assert_eq!(proto, "NEC");
            assert_eq!(decoded, code);
        }

        // 2. Samsung 32-bit
        let (t, _) = waveform::samsung_timings("E0E040BF", 80_000).unwrap();
        let raw = to_raw_durations(&t);
        let (found, _) = timings(&render_envelope(&raw, 0.02, false), RATE).unwrap();
        let (proto, decoded, _) = decode_protocol(&found);
        assert_eq!(proto, "Samsung");
        assert_eq!(decoded, "E0E040BF");

        // 3. LG 28-bit
        let (t, _) = waveform::lg_timings("88C0051", 80_000).unwrap();
        let raw = to_raw_durations(&t);
        let (found, _) = timings(&render_envelope(&raw, 0.02, false), RATE).unwrap();
        let (proto, decoded, _) = decode_protocol(&found);
        assert_eq!(proto, "LG");
        assert_eq!(decoded, "88C0051");

        // 4. Sony SIRC 12-bit, 15-bit, 20-bit
        for code in ["A90", "1234", "12345"] {
            let (_, frame) = waveform::sony_timings(code).unwrap();
            let raw = to_raw_durations(&frame.unwrap());
            let (found, _) = timings(&render_envelope(&raw, 0.02, false), RATE).unwrap();
            let (proto, decoded, _) = decode_protocol(&found);
            assert_eq!(proto, "Sony SIRC");
            assert_eq!(decoded, code);
        }

        // 5. Philips RC5 (both toggle=0 and toggle=1 decode to identical address+command)
        for toggle in [false, true] {
            let t = waveform::rc5_timings(0x00C, toggle, 80_000);
            let raw = to_raw_durations(&t);
            let (found, _) = timings(&render_envelope(&raw, 0.02, false), RATE).unwrap();
            let (proto, decoded, _) = decode_protocol(&found);
            assert_eq!(proto, "RC5");
            assert_eq!(decoded, "00C");
        }
    }

    #[test]
    fn polarity_carrier_hum_and_silence_checks() {
        let (t, _) = waveform::nec_timings("20DF10EF", 80_000).unwrap();
        let raw = to_raw_durations(&t);

        let (inv, _) = timings(&render_envelope(&raw, -0.02, false), RATE).unwrap();
        assert_eq!(decode_protocol(&inv).1, "20DF10EF");

        let (car, _) = timings(&render_envelope(&raw, 0.05, true), RATE).unwrap();
        assert_eq!(decode_protocol(&car).1, "20DF10EF");

        assert!(timings(&render_envelope(&[], 0.0, false), RATE).is_err());
        assert!(timings(&vec![0.0; RATE as usize], RATE).is_err());
    }

    #[test]
    fn unknown_protocol_falls_back_to_raw_never_fabricates() {
        let custom = vec![3500, 1750, 440, 440, 440, 1300, 440, 440, 440, 1300, 440];
        let (proto, code, summary) = decode_protocol(&custom);
        assert_eq!(proto, "RAW");
        assert_eq!(code, "3500 1750 440 440 440 1300 440 440 440 1300 440");
        assert!(summary.starts_with("RAW"));
        assert!(waveform::encode(&code, "RAW", 38.0, RATE, 80, 0.1).is_ok());
    }
}
