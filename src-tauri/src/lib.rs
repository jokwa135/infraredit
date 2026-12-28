//! INFRAREDit native backend commands. Audio remains disarmed on every launch.

mod audio;
mod capture;
mod hardware;
mod isleit;
mod wasapi;
mod waveform;

use audio::{AudioOutput, AudioStatus, IrEngine, Transmission};
use tauri::{Manager, State};

const ALLOWED_URLS: [&str; 2] = [
    "https://github.com/jokwa135/infraredit",
    "https://buymeacoffee.com/jokwa135",
];

#[tauri::command]
async fn list_audio_outputs(engine: State<'_, IrEngine>) -> Result<Vec<AudioOutput>, String> {
    engine.list()
}

#[tauri::command]
async fn set_audio_output(
    device: String,
    port: Option<String>,
    engine: State<'_, IrEngine>,
) -> Result<AudioStatus, String> {
    engine.select(device, port.unwrap_or_else(|| "Front".into()))
}

#[tauri::command]
async fn test_ir_output(
    carrier_khz: f32,
    level: f32,
    full_hardware_gain: Option<bool>,
    drive: Option<String>,
    duration_ms: Option<u32>,
    single_led: Option<bool>,
    engine: State<'_, IrEngine>,
) -> Result<AudioStatus, String> {
    let drive = audio::Drive::parse(drive.as_deref().unwrap_or("Opposite"))?;
    engine.probe(
        carrier_khz,
        level,
        full_hardware_gain.unwrap_or(false),
        drive,
        duration_ms.unwrap_or(150),
        single_led.unwrap_or(false),
    )
}

#[tauri::command]
async fn list_capture_inputs() -> Result<Vec<capture::CaptureInput>, String> {
    tauri::async_runtime::spawn_blocking(capture::inputs)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn capture_ir(
    input: Option<String>,
    seconds: Option<u32>,
) -> Result<capture::Captured, String> {
    isleit::push_widget("Capture", "Capturing", true);
    let captured = tauri::async_runtime::spawn_blocking(move || {
        capture::listen(input, seconds.unwrap_or(4))
    })
    .await
    .map_err(|e| e.to_string())??;
    isleit::send_toast("IR Captured", &captured.summary);
    Ok(captured)
}

#[tauri::command]
async fn audio_status(engine: State<'_, IrEngine>) -> Result<AudioStatus, String> {
    engine.status()
}

#[tauri::command]
async fn set_audio_armed(
    confirmed_ir_only: bool,
    engine: State<'_, IrEngine>,
) -> Result<AudioStatus, String> {
    engine.arm(confirmed_ir_only)
}

#[tauri::command]
async fn transmit_ir(
    request: Transmission,
    engine: State<'_, IrEngine>,
) -> Result<AudioStatus, String> {
    engine.transmit(request)
}

#[tauri::command]
async fn stop_blast(engine: State<'_, IrEngine>) -> Result<AudioStatus, String> {
    engine.stop()
}

#[tauri::command]
fn sync_isleit_state(remote: String, state: String) {
    let pulse = matches!(state.as_str(), "Sending" | "Repeating" | "Capturing");
    isleit::push_widget(&remote, &state, pulse);
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !ALLOWED_URLS.contains(&url.as_str()) {
        return Err("URL not permitted.".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn fit_remote_window(window: tauri::Window, height: f64) -> Result<(), String> {
    if !height.is_finite() || !(120.0..=4096.0).contains(&height) {
        return Err("Invalid window height.".to_string());
    }
    window
        .set_size(tauri::LogicalSize::new(360.0, height))
        .map_err(|error| error.to_string())
}

pub fn run() {
    #[cfg(windows)]
    {
        if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none()
            && std::path::Path::new(r"D:\AI\Data").exists()
        {
            std::env::set_var(
                "WEBVIEW2_USER_DATA_FOLDER",
                r"D:\AI\Data\State\INFRAREDit\WebView2",
            );
        }
    }

    isleit::register_plugin();
    isleit::push_widget("INFRAREDit", "Disarmed", false);

    tauri::Builder::default()
        .manage(IrEngine::new())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<IrEngine>().arm(false).is_err() {
                    api.prevent_close();
                    return;
                }
                isleit::clear_widget();
            }
        })
        .invoke_handler(tauri::generate_handler![
            fit_remote_window,
            list_audio_outputs,
            set_audio_output,
            audio_status,
            set_audio_armed,
            transmit_ir,
            stop_blast,
            test_ir_output,
            list_capture_inputs,
            capture_ir,
            sync_isleit_state,
            open_external_url
        ])
        .run(tauri::generate_context!())
        .expect("error while running INFRAREDit");
}
