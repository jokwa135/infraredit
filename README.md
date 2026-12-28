<p align="center">
  <img src="assets/infraredit-256.png" alt="INFRAREDit Icon" width="112" />
</p>

<h1 align="center">INFRAREDit</h1>

<p align="center">
  <strong>Universal frosted-glass IR remote that turns any 3.5mm audio jack into a multi-protocol infrared blaster</strong>
</p>

<p align="center">
  <a href="https://www.jsxcreatives.com"><img src="assets/jsx-creatives-logo.png" alt="JSX Creatives" height="36" /></a>
</p>

<p align="center">
  <a href="https://github.com/jokwa135/infraredit/releases/latest"><img src="https://img.shields.io/github/v/release/jokwa135/infraredit?style=flat-square&color=111111" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-111111?style=flat-square" alt="Windows | macOS | Linux" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" alt="MIT License" /></a>
  <a href="https://buymeacoffee.com/jokwa135"><img src="https://img.shields.io/badge/Buy_Me_a_Coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black" alt="Buy Me a Coffee" /></a>
</p>

<p align="center">
  <img src="docs/screenshots/remote.png" alt="INFRAREDit Compact Remote" width="380" />
</p>

**INFRAREDit** is a compact, frameless desktop infrared remote built with Tauri 2 and Rust. Plug a DIY 3.5mm IR LED blaster into any stereo or surround audio jack and control your TV, soundbar, air conditioner, LED strips, fan, or media box right from your desktop — no proprietary USB hub or cloud account required.

## More Views

<table>
  <tr>
    <td align="center" width="33%">
      <img src="docs/screenshots/settings.png" alt="INFRAREDit Output Settings" /><br />
      <sub>Output &amp; Port Routing</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/screenshots/capture.png" alt="INFRAREDit Capture &amp; Edit Button" /><br />
      <sub>IR Capture &amp; Protocol Editor</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/screenshots/about.png" alt="INFRAREDit About" /><br />
      <sub>About</sub>
    </td>
  </tr>
</table>

## Highlights

- **Compact Frosted-Glass Remote**: Frameless, content-fitting black glass window with crisp white symbols, symbol-only click glow, vertical Volume/Channel/Temperature steppers, and `GoldmanUI` typography.
- **Complete Multi-Protocol IR Engine**: Accurate phase-continuous carrier synthesis for **NEC** (standard 32-bit, extended 16-bit, and NEC repeat frames), **Samsung 32-bit**, **LG 28-bit** (checksum-verified), **Sony SIRC** (12/15/20-bit at 40 kHz), **Philips RC5** (Manchester bi-phase with automatic toggle bit at 36 kHz), **Panasonic A75C2454**, **RAW** microsecond timings, and **Pronto Hex** (`0000 ...`).
- **True One-Shot & Repeat Control**: Tap any button for a single frame or toggle **Repeat** to blast continuously until **Stop** (`Space` / `Esc`), backed by a native 30-second safety cap.
- **Real IR Signal Capture & Auto-Decode**: Plug an IR sensor or LED receiver into any audio input to capture real remote buttons — automatically decodes NEC, Samsung, LG, Sony SIRC, and RC5 or saves exact RAW timings.
- **Flipper Zero `.ir` & JSON Library**: Starter presets for TVs (LG, Samsung, Sony), soundbars (JBL, Sony), ACs (Panasonic, LG), RGB LED strips, fans, and media boxes, plus full remote/button editing, reordering, JSON backup/restore, and one-click Flipper Zero `.ir` import.
- **Explicit Arming Safety Gate**: Audio output always launches **disarmed** and opens the sound device only while transmitting, keeping non-selected channels strictly silent (`0.0`).

## DIY 3.5mm IR Blaster Compatibility

INFRAREDit synthesizes phase-continuous opposite-phase (`L` / `-R`) waveforms tailored to your sound card's negotiated sample rate:

| Blaster Wiring | Minimum Sample Rate | Electrical Carrier | Optical Carrier |
| :--- | :--- | :--- | :--- |
| **Dual Antiparallel IR LEDs** (default) | 48 kHz (any sound card / USB DAC) | 18–20 kHz | 36–40 kHz (LEDs fire on alternating half-cycles) |
| **Single IR LED** (`Single LED` toggle) | 96 kHz or 192 kHz | 36–40 kHz | 36–40 kHz direct |

**Supported Output Ports**:
- **Front L/R** (channels 0/1) — works on any stereo 3.5mm jack, USB audio adapter, Windows, macOS, or Linux.
- **Rear L/R** (channels 4/5) & **Center / Sub** (channels 2/3) — available on 5.1 / 7.1 sound cards without touching your front speakers.
- **Side L/R** (channels 6/7) — available on 7.1 sound cards.

On Windows, INFRAREDit uses **WASAPI Exclusive** mode when supported (bypassing Windows audio DSP and optional reversible per-channel hardware gain), and falls back cleanly to CPAL audio on shared/USB outputs, macOS (CoreAudio), and Linux (ALSA/PipeWire).

## ISLEit Integration

When [ISLEit](https://github.com/jokwa135/isleit) is running on Windows, INFRAREDit connects automatically over loopback JSON-RPC 2.0 (non-blocking 250 ms timeout):

- Registers `%LOCALAPPDATA%\ISLEit\plugins\infraredit.json` (`id: "infraredit"`) on startup.
- Pushes a live dashboard card showing your active remote and live state (`Disarmed`, `Armed`, `Sending`, `Repeating`, `Capturing`).
- Triggers crisp island toasts when IR commands transmit or new buttons are captured.
- Removes its live card cleanly on exit.

## Download & Install

Grab the latest release from [GitHub Releases](https://github.com/jokwa135/infraredit/releases):

- **Windows (x64)**: Run `INFRAREDit-Setup-1.0.0-x64.exe` or extract `infraredit-1.0.0-win-x64.zip` and launch `infraredit.exe`.
- **macOS**: Open `INFRAREDit_1.0.0_*.dmg` and drag **INFRAREDit** into Applications.
- **Linux (x64)**: Install the `.deb` package or run the `.AppImage`.

## Building & Testing

```powershell
# Frontend type-check and bundle
npm ci
npx tsc --noEmit
npm run build

# Rust unit tests & lints
cd src-tauri
cargo test --lib
cargo clippy --all-targets -- -D warnings

# Release binary
cargo build --release --features custom-protocol

# Windows portable ZIP + Inno Setup installer
cd ..
.\installer\build-win-dist.ps1
```

## License

MIT — see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Support

INFRAREDit is free and open-source, built by [JSX Creatives](https://www.jsxcreatives.com). If it saved you from hunting for a lost remote, you can support development on [Buy Me a Coffee](https://buymeacoffee.com/jokwa135).
