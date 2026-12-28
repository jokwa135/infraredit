//! Offline IR envelope & carrier synthesis for 3.5mm audio-jack IR blasters.
//!
//! - Antiparallel dual-LED mode (default, works at 48 kHz+): synthesizes a phase-continuous
//!   sine carrier at half the optical frequency (e.g. 19 kHz electrical -> 38 kHz optical).
//! - Single-LED mode (96 kHz+): synthesizes the direct optical carrier (36 / 38 / 40 kHz).
//!
//! Supported protocols:
//! - NEC (standard 32-bit + extended 16-bit address + NEC repeat frames)
//! - Samsung (32-bit TV protocol)
//! - LG (28-bit with 4-bit nibble checksum + repeat frames)
//! - Sony SIRC (12-bit, 15-bit, and 20-bit, 40 kHz carrier, 45 ms frame period)
//! - Philips RC5 (Manchester bi-phase with automatic toggle bit, 36 kHz carrier)
//! - Panasonic A75C2454 (captured 3x32-bit window AC protocol)
//! - RAW (arbitrary mark/space microsecond arrays AND Pronto Hex `0000 ...` codes)

use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_LEVEL: f32 = 1.0;
pub const MAX_RUN_SECONDS: u16 = 30;

pub struct Encoded {
    pub first: Vec<f32>,
    pub repeated: Vec<f32>,
}

/// (is_mark, duration in microseconds)
pub type Timings = Vec<(bool, u64)>;

pub fn parse_code(code: &str) -> Result<u32, String> {
    if code.len() != 8 || !code.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("NEC32 requires exactly 8 hexadecimal digits.".into());
    }
    u32::from_str_radix(code, 16).map_err(|_| "Invalid NEC32 code".into())
}

fn parse_hex(code: &str, digits: &[usize], message: &str) -> Result<u32, String> {
    if !digits.contains(&code.len()) || !code.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(message.into());
    }
    u32::from_str_radix(code, 16).map_err(|_| message.into())
}

struct Builder {
    rate: u32,
    frequency: f64,
    level: f32,
    elapsed_us: u64,
    samples: Vec<f32>,
}

impl Builder {
    fn new(rate: u32, optical_khz: f32, level: f32, single: bool) -> Self {
        Self {
            rate,
            frequency: optical_khz as f64 * if single { 1000.0 } else { 500.0 },
            level,
            elapsed_us: 0,
            samples: Vec::new(),
        }
    }

    fn append(&mut self, mark: bool, us: u64) {
        self.elapsed_us += us;
        let end = ((self.elapsed_us * self.rate as u64 + 500_000) / 1_000_000) as usize;
        while self.samples.len() < end {
            let phase = TAU * self.frequency * self.samples.len() as f64 / self.rate as f64;
            self.samples
                .push(if mark { phase.sin() as f32 * self.level } else { 0.0 });
        }
    }
}

fn render(
    timings: &[(bool, u64)],
    rate: u32,
    optical_khz: f32,
    level: f32,
    single: bool,
) -> Vec<f32> {
    let mut signal = Builder::new(rate, optical_khz, level, single);
    for &(mark, us) in timings {
        signal.append(mark, us);
    }
    signal.samples
}

fn pulse_distance(
    header: (u64, u64),
    bit_mark: u64,
    one: u64,
    zero: u64,
    code: u32,
    bits: u32,
    gap_us: u64,
) -> Timings {
    let mut t = vec![(true, header.0), (false, header.1)];
    for bit in (0..bits).rev() {
        t.push((true, bit_mark));
        t.push((false, if code >> bit & 1 == 1 { one } else { zero }));
    }
    t.push((true, bit_mark));
    t.push((false, gap_us));
    t
}

/// NEC32 (standard 8-bit + inverted address AND extended 16-bit address, MSB-first).
pub fn nec_timings(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>), String> {
    let code = parse_code(code)?;
    let first = pulse_distance((9000, 4500), 560, 1690, 560, code, 32, gap_us);
    let repeated = vec![(true, 9000), (false, 2250), (true, 560), (false, gap_us)];
    Ok((first, Some(repeated)))
}

/// Samsung 32-bit TV protocol (4.48 ms header, full frame repeats on hold).
pub fn samsung_timings(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>), String> {
    let first = pulse_distance((4480, 4480), 560, 1680, 560, parse_code(code)?, 32, gap_us);
    Ok((first.clone(), Some(first)))
}

/// LG 28-bit (8-bit address, 16-bit command, 4-bit checksum), MSB-first.
pub fn lg_timings(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>), String> {
    let value = parse_hex(code, &[7], "LG requires 7 hexadecimal digits.")?;
    let command = (value >> 4) & 0xFFFF;
    let checksum = (0..4).map(|n| (command >> (4 * n)) & 0xF).sum::<u32>() & 0xF;
    if checksum != value & 0xF {
        return Err(format!("LG checksum mismatch (expected {checksum:X})."));
    }
    let first = pulse_distance((8500, 4250), 550, 1600, 550, value, 28, gap_us);
    let repeated = vec![(true, 8500), (false, 2250), (true, 550), (false, gap_us)];
    Ok((first, Some(repeated)))
}

/// Sony SIRC: 3, 4 or 5 hex digits select 12, 15 or 20 bits. 45 ms period, sent 3x.
pub fn sony_timings(code: &str) -> Result<(Timings, Option<Timings>), String> {
    const MESSAGE: &str = "Sony SIRC requires 3, 4 or 5 hexadecimal digits.";
    let value = parse_hex(code, &[3, 4, 5], MESSAGE)?;
    let bits = match code.len() {
        3 => 12,
        4 => 15,
        _ => 20,
    };
    if value >> bits != 0 {
        return Err(MESSAGE.into());
    }
    let mut frame = vec![(true, 2400), (false, 600)];
    for bit in (0..bits).rev() {
        frame.push((true, if value >> bit & 1 == 1 { 1200 } else { 600 }));
        frame.push((false, 600));
    }
    let used: u64 = frame.iter().map(|(_, us)| us).sum();
    if let Some(last) = frame.last_mut() {
        last.1 += 45_000_u64.saturating_sub(used);
    }
    let first = [frame.clone(), frame.clone(), frame.clone()].concat();
    Ok((first, Some(frame)))
}

static RC5_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Philips RC5: 3 hex digits = 5-bit address << 6 | 6-bit command.
/// Manchester bi-phase, 889 µs half-bits, 1 = space then mark.
pub fn rc5_timings(value: u32, toggle: bool, gap_us: u64) -> Timings {
    let mut bits = vec![true, true, toggle];
    bits.extend((0..11).rev().map(|bit| value >> bit & 1 == 1));
    let mut t: Timings = Vec::new();
    for one in bits {
        for mark in [!one, one] {
            match t.last_mut() {
                Some(last) if last.0 == mark => last.1 += 889,
                None if !mark => {}
                _ => t.push((mark, 889)),
            }
        }
    }
    let used: u64 = t.iter().map(|(_, us)| us).sum();
    let gap = gap_us.max(113_778_u64.saturating_sub(used));
    match t.last_mut() {
        Some(last) if !last.0 => last.1 += gap,
        _ => t.push((false, gap)),
    }
    t
}

fn rc5(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>), String> {
    let value = parse_hex(code, &[3], "RC5 requires 3 hexadecimal digits.")? & 0x7FF;
    let toggle = !RC5_TOGGLE.fetch_xor(true, Ordering::Relaxed);
    let frame = rc5_timings(value, toggle, gap_us);
    Ok((frame.clone(), Some(frame)))
}

/// Pronto Hex parser (`0000 <freq_div> <once_pairs> <repeat_pairs> ...`).
/// Returns `(first, repeated, carrier_khz)`.
pub fn parse_pronto(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>, f32), String> {
    const MESSAGE: &str = "Invalid Pronto Hex code.";
    let words: Vec<u16> = code
        .split_whitespace()
        .map(|part| {
            if part.len() != 4 {
                return Err(MESSAGE.to_string());
            }
            u16::from_str_radix(part, 16).map_err(|_| MESSAGE.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;

    if words.len() < 6 || words[0] != 0x0000 || words[1] == 0 {
        return Err(MESSAGE.into());
    }
    let period_us = words[1] as f64 * 0.241246;
    let carrier_khz = (1000.0 / period_us) as f32;
    if !(30.0..=56.0).contains(&carrier_khz) {
        return Err(format!("Unsupported Pronto carrier: {carrier_khz:.1} kHz."));
    }
    let once_pairs = words[2] as usize;
    let repeat_pairs = words[3] as usize;
    let total_pairs = once_pairs + repeat_pairs;
    if total_pairs == 0 || total_pairs > 256 || words.len() != 4 + total_pairs * 2 {
        return Err(MESSAGE.into());
    }

    let to_timings = |slice: &[u16]| -> Result<Timings, String> {
        let mut out = Vec::with_capacity(slice.len() + 1);
        for (i, &cycles) in slice.iter().enumerate() {
            let us = (cycles as f64 * period_us).round() as u64;
            if !(10..=250_000).contains(&us) {
                return Err("Pronto pulse duration out of range.".into());
            }
            out.push((i % 2 == 0, us));
        }
        if let Some(last) = out.last_mut() {
            if !last.0 {
                last.1 = last.1.max(gap_us);
            } else {
                out.push((false, gap_us));
            }
        }
        Ok(out)
    };

    let once_end = 4 + once_pairs * 2;
    let once = if once_pairs > 0 {
        Some(to_timings(&words[4..once_end])?)
    } else {
        None
    };
    let repeat = if repeat_pairs > 0 {
        Some(to_timings(&words[once_end..])?)
    } else {
        None
    };

    let total_us: u64 = once
        .iter()
        .chain(repeat.iter())
        .flatten()
        .map(|(_, us)| *us)
        .sum();
    if total_us > 2_500_000 {
        return Err("Pronto signal exceeds 2.5 seconds.".into());
    }

    match (once, repeat) {
        (Some(first), Some(rep)) => Ok((first, Some(rep), carrier_khz)),
        (Some(first), None) => Ok((first.clone(), Some(first), carrier_khz)),
        (None, Some(rep)) => Ok((rep.clone(), Some(rep), carrier_khz)),
        (None, None) => Err(MESSAGE.into()),
    }
}

fn looks_like_pronto(code: &str) -> bool {
    let mut parts = code.split_whitespace();
    matches!(parts.next(), Some("0000"))
        && parts
            .next()
            .is_some_and(|w| w.len() == 4 && w.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// RAW: microsecond durations (mark first, alternating) OR Pronto Hex (`0000 ...`).
fn raw(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>, Option<f32>), String> {
    if looks_like_pronto(code) {
        let (first, rep, khz) = parse_pronto(code, gap_us)?;
        return Ok((first, rep, Some(khz)));
    }
    const MESSAGE: &str = "RAW requires 1-512 microsecond durations (10-200000 each).";
    let values = code
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.trim_start_matches(['+', '-'])
                .parse::<u64>()
                .map_err(|_| MESSAGE.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if values.is_empty()
        || values.len() > 512
        || values.iter().any(|v| !(10..=200_000).contains(v))
    {
        return Err(MESSAGE.into());
    }
    if values.iter().sum::<u64>() > 2_000_000 {
        return Err("RAW signals are limited to 2 seconds.".into());
    }
    let mut t: Timings = values
        .iter()
        .enumerate()
        .map(|(i, &us)| (i % 2 == 0, us))
        .collect();
    t.push((false, gap_us));
    Ok((t.clone(), Some(t), None))
}

/// Captured Panasonic A75C2454 format. Single-shot only.
fn panasonic_a75c2454(code: &str, gap_us: u64) -> Result<(Timings, Option<Timings>), String> {
    let code = parse_code(code)?;
    let bytes = code.to_le_bytes();
    if bytes[0] != bytes[1] || bytes[2] != bytes[3] {
        return Err("A75C2454 requires duplicated command and address bytes.".into());
    }
    const T: u64 = 438;
    let mut t = Vec::new();
    for _ in 0..3 {
        t.push((true, 8 * T));
        t.push((false, 8 * T));
        for bit in 0..32 {
            t.push((true, 2 * T));
            t.push((false, if code >> bit & 1 == 1 { 6 * T } else { 2 * T }));
        }
    }
    t.extend([(true, 8 * T), (false, 8 * T), (true, 2 * T), (false, gap_us)]);
    Ok((t, None))
}

#[cfg(test)]
pub fn encode(
    code: &str,
    protocol: &str,
    optical_khz: f32,
    rate: u32,
    gap_ms: u16,
    level: f32,
) -> Result<Encoded, String> {
    encode_for(code, protocol, optical_khz, rate, gap_ms, level, false)
}

pub fn encode_for(
    code: &str,
    protocol: &str,
    optical_khz: f32,
    rate: u32,
    gap_ms: u16,
    level: f32,
    single: bool,
) -> Result<Encoded, String> {
    if !level.is_finite() || level <= 0.0 || level > MAX_LEVEL {
        return Err("Output level must be between 1% and 100%.".into());
    }
    if !(80..=2000).contains(&gap_ms) {
        return Err("Post-frame gap must be 80-2000 ms.".into());
    }
    let gap_us = gap_ms as u64 * 1000;
    let (first, repeated, carrier_override) = match protocol {
        "NEC" => {
            let (f, r) = nec_timings(code, gap_us)?;
            (f, r, None)
        }
        "Samsung" => {
            let (f, r) = samsung_timings(code, gap_us)?;
            (f, r, None)
        }
        "Panasonic A75C2454" => {
            let (f, r) = panasonic_a75c2454(code, gap_us)?;
            (f, r, None)
        }
        "LG" => {
            let (f, r) = lg_timings(code, gap_us)?;
            (f, r, None)
        }
        "Sony SIRC" => {
            let (f, r) = sony_timings(code)?;
            (f, r, None)
        }
        "RC5" => {
            let (f, r) = rc5(code, gap_us)?;
            (f, r, None)
        }
        "RAW" => raw(code, gap_us)?,
        _ => return Err(format!("{protocol} is not supported.")),
    };

    let effective_khz = carrier_override.unwrap_or(optical_khz);
    if !effective_khz.is_finite() || !(30.0..=56.0).contains(&effective_khz) {
        return Err("Carrier frequency must be 30-56 kHz.".into());
    }
    if single && (rate as f64) < effective_khz as f64 * 2400.0 {
        return Err("Single-LED mode requires a 96 kHz+ audio output.".into());
    }
    if rate < 44_100 || (!single && effective_khz as f64 * 1000.0 >= rate as f64) {
        return Err("Sample rate is too low for this carrier frequency.".into());
    }

    Ok(Encoded {
        first: render(&first, rate, effective_khz, level, single),
        repeated: repeated.map_or_else(
            || vec![0.0],
            |t| render(&t, rate, effective_khz, level, single),
        ),
    })
}

pub fn probe(
    optical_khz: f32,
    rate: u32,
    level: f32,
    mark_ms: u32,
    single: bool,
) -> Result<Encoded, String> {
    let _ = encode_for("00000000", "NEC", optical_khz, rate, 80, level, single)?;
    if !(50..=1000).contains(&mark_ms) {
        return Err("Probe duration must be 50-1000 ms.".into());
    }
    let mut signal = Builder::new(rate, optical_khz, level, single);
    signal.append(true, mark_ms as u64 * 1000);
    signal.append(false, 50_000);
    Ok(Encoded {
        first: signal.samples,
        repeated: vec![0.0],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(us: u64, rate: u32) -> usize {
        ((us * rate as u64 + 500_000) / 1_000_000) as usize
    }

    #[test]
    fn diagnostic_is_bounded_and_validated() {
        let encoded = probe(38.0, 48000, 0.05, 100, false).unwrap();
        assert_eq!(encoded.first.len(), 7200);
        assert!(encoded.first[4800..].iter().all(|s| *s == 0.0));
        assert!(encoded.first.iter().all(|s| s.abs() <= 0.05001));
        for level in [0.0, -0.1, 1.01, f32::NAN] {
            assert!(probe(38.0, 48000, level, 100, false).is_err());
        }
        for ms in [0, 49, 1001] {
            assert!(probe(38.0, 48000, 0.05, ms, false).is_err());
        }
    }

    #[test]
    fn legacy_panasonic_is_not_encoded_as_nec() {
        let frame = encode("33339191", "Panasonic A75C2454", 38.0, 48000, 80, 0.2).unwrap();
        let total_us = 3 * (16 + 32 * 2 + 14 * 6 + 18 * 2) * 438 + 18 * 438 + 80_000;
        assert_eq!(frame.first.len(), samples(total_us as u64, 48000));
        assert!(frame.first[168..336].iter().all(|x| *x == 0.0));
        assert!(frame.first[336..378].iter().any(|x| *x != 0.0));
        assert_eq!(frame.repeated, vec![0.0]);
    }

    #[test]
    fn malformed_codes_are_not_repaired() {
        for code in ["", "not-a-code!", "0x20DF10EF", "20DF 10EF", "1234567", "123456789"] {
            assert!(parse_code(code).is_err(), "{code}");
        }
        assert_eq!(parse_code("20DF10EF").unwrap(), 0x20df10ef);
    }

    #[test]
    fn unsupported_settings_are_rejected() {
        assert!(encode("20DF10EF", "RC6", 38.0, 48000, 400, 0.05).is_err());
        for level in [0.0, -0.1, 1.01, f32::NAN] {
            assert!(encode("20DF10EF", "NEC", 38.0, 48000, 400, level).is_err());
        }
        assert!(encode("20DF10EF", "NEC", 38.0, 32000, 400, 0.05).is_err());
    }

    #[test]
    fn durations_follow_negotiated_rate_without_cumulative_rounding_drift() {
        for rate in [44100, 48000, 96000] {
            for (code, ones) in [("00000000", 0), ("FFFFFFFF", 32), ("20DF10EF", 16)] {
                let encoded = encode(code, "NEC", 38.0, rate, 80, 0.05).unwrap();
                let us = 9000u64 + 4500 + 32 * 560 + (32 - ones) * 560 + ones * 1690 + 560 + 80000;
                assert_eq!(encoded.first.len(), samples(us, rate));
                assert_eq!(encoded.repeated.len(), samples(91810, rate));
            }
        }
    }

    #[test]
    fn electrical_carrier_is_nineteen_khz_at_48khz_and_38khz_in_single_mode() {
        let dual = encode("00000000", "NEC", 38.0, 48000, 80, 0.05).unwrap();
        for n in 0..432 {
            let expected = (TAU * 19000.0 * n as f64 / 48000.0).sin() as f32 * 0.05;
            assert!((dual.first[n] - expected).abs() < 1e-6);
        }
        assert!(dual.first[432..648].iter().all(|x| *x == 0.0));

        let single = encode_for("20DF10EF", "NEC", 38.0, 96_000, 80, 0.05, true).unwrap();
        for n in 0..200 {
            let expected = (TAU * 38_000.0 * n as f64 / 96_000.0).sin() as f32 * 0.05;
            assert!((single.first[n] - expected).abs() < 1e-6);
        }
        assert!(encode_for("20DF10EF", "NEC", 38.0, 48_000, 80, 0.05, true).is_err());
    }

    #[test]
    fn nec_standard_and_extended_16bit_address_encode_accurately() {
        // Extended 16-bit NEC address (0x0202, command 0xF50A)
        let (t, rep) = nec_timings("0202F50A", 80_000).unwrap();
        assert_eq!(&t[..2], &[(true, 9000), (false, 4500)]);
        assert_eq!(t.len(), 2 + 64 + 2);
        assert_eq!(rep.unwrap(), vec![(true, 9000), (false, 2250), (true, 560), (false, 80_000)]);
    }

    #[test]
    fn samsung_uses_short_header_and_repeats_full_frame() {
        let (first, repeated) = samsung_timings("E0E040BF", 80_000).unwrap();
        assert_eq!(&first[..2], &[(true, 4480), (false, 4480)]);
        assert_eq!(repeated.unwrap(), first);
    }

    #[test]
    fn lg_28_bit_timings_and_checksum() {
        let (t, rep) = lg_timings("88C0051", 80_000).unwrap();
        assert_eq!(t.len(), 2 + 28 * 2 + 2);
        assert_eq!(&t[..2], &[(true, 8500), (false, 4250)]);
        assert_eq!(rep.unwrap(), vec![(true, 8500), (false, 2250), (true, 550), (false, 80_000)]);
        assert!(lg_timings("88C0052", 80_000).is_err());
    }

    #[test]
    fn sony_12_15_20_bit_frames_are_45ms_and_sent_three_times() {
        let (first, rep) = sony_timings("A90").unwrap();
        let frame = rep.unwrap();
        assert_eq!(frame.len(), 2 + 12 * 2);
        assert_eq!(frame.iter().map(|x| x.1).sum::<u64>(), 45_000);
        assert_eq!(first, [frame.clone(), frame.clone(), frame].concat());
        for (code, bits) in [("1234", 15), ("12345", 20)] {
            let (_, f) = sony_timings(code).unwrap();
            let f = f.unwrap();
            assert_eq!(f.len(), 2 + bits * 2);
            assert_eq!(f.iter().map(|x| x.1).sum::<u64>(), 45_000);
        }
    }

    #[test]
    fn rc5_manchester_timings_and_toggle() {
        let t0 = rc5_timings(0x00C, false, 0);
        let t1 = rc5_timings(0x00C, true, 0);
        assert_ne!(t0, t1);
        assert_eq!(t0.iter().map(|x| x.1).sum::<u64>(), 113_778);
        let (a, _) = rc5("00C", 80_000).unwrap();
        let (b, _) = rc5("00C", 80_000).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn raw_and_pronto_hex_parse_and_encode() {
        let (t, rep, khz) = raw("+9000 -4500, 560 560\n560", 80_000).unwrap();
        assert_eq!(khz, None);
        assert_eq!(t.len(), 6);
        assert_eq!(rep.unwrap(), t);

        // Standard Pronto Hex: 38.0 kHz (006D), 2 once pairs (9000/4500, 560/560), 2 repeat pairs (9000/2250, 560/96000)
        let pronto = "0000 006D 0002 0002 0156 00AB 0015 0015 0156 0055 0015 0E4C";
        let (first, rep, freq) = parse_pronto(pronto, 80_000).unwrap();
        assert!((freq - 38.0).abs() < 0.2);
        assert!(first[0].0 && first[0].1.abs_diff(9000) < 60);
        assert!(!first[1].0 && first[1].1.abs_diff(4500) < 60);
        let rep = rep.unwrap();
        assert!(rep[0].0 && rep[0].1.abs_diff(9000) < 60);
        assert!(!rep[1].0 && rep[1].1.abs_diff(2250) < 60);

        let encoded = encode(pronto, "RAW", 38.0, 48_000, 80, 0.5).unwrap();
        assert!(!encoded.first.is_empty());
        assert!(!encoded.repeated.is_empty());

        // Malformed Pronto rejected
        assert!(parse_pronto("0000 006D 0005 0000 0015 0015", 80_000).is_err());
    }
}
