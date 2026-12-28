# INFRAREDit

Canonical source repository: `D:\AI\Projects\IR-Apps\A`

## Stack
- **Frontend**: React 19, TypeScript, Vite 7, Tailwind CSS 4, `GoldmanUI` (`src/assets/fonts/GoldmanUI-Regular.ttf`), vendored Material Symbols (`src/assets/material/`).
- **Backend**: Tauri 2 + Rust (`src-tauri/`, crate `infraredit`, lib `infraredit_lib`).
  - `waveform.rs`: NEC (standard + extended 16-bit + repeat frames), Samsung 32-bit, LG 28-bit (checksum verified), Sony SIRC (12/15/20-bit), Philips RC5 (Manchester + toggle), Panasonic A75C2454, RAW microsecond timings, and Pronto Hex (`0000 ...`).
  - `audio.rs` + `wasapi.rs` + `hardware.rs`: Cross-platform audio output (Windows WASAPI Exclusive + CPAL fallback, macOS CoreAudio / Linux ALSA via CPAL) with dynamic Front / Rear / Center / Side channel-pair routing and arm/disarm safety gate.
  - `capture.rs`: Real microphone/line-in IR envelope capture with automatic NEC/Samsung/LG/Sony SIRC/RC5 protocol decoding and exact RAW fallback.
  - `isleit.rs`: Non-blocking loopback JSON-RPC 2.0 integration with ISLEit (250 ms timeout, plugin manifest, live widget card, toasts, clean exit removal).

## Hardware & Safety Rules
- Audio output starts **disarmed** on every launch and is opened only during active transmission.
- Never install audio drivers or alter OS default playback devices or surround configuration during development or testing.
- Run frontend build (`npm run build`) before `cargo build --release --features custom-protocol`.
