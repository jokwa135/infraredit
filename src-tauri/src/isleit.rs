//! Non-blocking ISLEit companion integration (JSON-RPC 2.0 over loopback TCP + plugin manifest).

use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

const PLUGIN_ID: &str = "infraredit";
const PLUGIN_NAME: &str = "INFRAREDit";
const ACCENT_HEX: &str = "#F43F5E";
const TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Deserialize)]
pub struct RpcConfig {
    pub port: u16,
    pub token: String,
}

fn isleit_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("ISLEit"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(|p| PathBuf::from(p).join("ISLEit"))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/ISLEit"))
            })
    }
}

fn load_rpc_config() -> Option<RpcConfig> {
    let path = isleit_dir()?.join("rpc.json");
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn current_exe_string() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(String::from))
        .unwrap_or_else(|| "INFRAREDit.exe".into())
}

/// Writes the drop-in plugin manifest `%LOCALAPPDATA%\ISLEit\plugins\infraredit.json`.
pub fn write_plugin_manifest() -> std::io::Result<()> {
    let Some(base) = isleit_dir() else {
        return Ok(());
    };
    let plugins_dir = base.join("plugins");
    std::fs::create_dir_all(&plugins_dir)?;
    let manifest = json!({
        "id": PLUGIN_ID,
        "name": PLUGIN_NAME,
        "command": current_exe_string(),
        "accent": ACCENT_HEX,
        "enabled": true,
    });
    let path = plugins_dir.join("infraredit.json");
    std::fs::write(path, serde_json::to_string_pretty(&manifest)?)
}

/// Sends a single JSON-RPC 2.0 HTTP POST request to an ISLEit endpoint with a 250 ms timeout.
pub fn send_rpc(config: &RpcConfig, method: &str, mut params: Value) -> Result<Value, String> {
    if let Some(obj) = params.as_object_mut() {
        obj.insert("token".into(), Value::String(config.token.clone()));
    }
    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    });
    let body = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));

    let request = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        config.port,
        body.len(),
        body
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| e.to_string())?;
    let _ = stream.flush();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    if let Some((_, resp_body)) = response.split_once("\r\n\r\n") {
        if let Ok(parsed) = serde_json::from_str::<Value>(resp_body.trim()) {
            return Ok(parsed);
        }
    }
    Ok(json!({ "ok": true }))
}

fn dispatch_async(method: &'static str, params: Value) {
    std::thread::spawn(move || {
        if let Some(cfg) = load_rpc_config() {
            let _ = send_rpc(&cfg, method, params);
        }
    });
}

pub fn register_plugin() {
    let _ = write_plugin_manifest();
    let cmd = current_exe_string();
    dispatch_async(
        "isleit.registerPlugin",
        json!({
            "id": PLUGIN_ID,
            "name": PLUGIN_NAME,
            "description": "Universal IR remote over 3.5mm audio jack",
            "accent": ACCENT_HEX,
            "command": cmd,
            "enabled": true,
        }),
    );
}

pub fn push_widget(remote: &str, state: &str, pulse: bool) {
    let cmd = current_exe_string();
    dispatch_async(
        "isleit.pushWidget",
        json!({
            "id": PLUGIN_ID,
            "title": PLUGIN_NAME,
            "value": state,
            "sub": remote,
            "accent": ACCENT_HEX,
            "pulse": pulse,
            "command": cmd,
        }),
    );
}

pub fn send_toast(title: &str, value: &str) {
    dispatch_async(
        "isleit.toast",
        json!({
            "title": title,
            "value": value,
            "accent": ACCENT_HEX,
            "duration_ms": 2200,
        }),
    );
}

/// Synchronous best-effort clear on app exit (bounded by 250 ms timeout).
pub fn clear_widget() {
    if let Some(cfg) = load_rpc_config() {
        let _ = send_rpc(&cfg, "isleit.removeWidget", json!({ "id": PLUGIN_ID }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    fn mock_server(expected_requests: usize) -> (u16, std::thread::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut received = Vec::new();
            for _ in 0..expected_requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; content_len];
                reader.read_exact(&mut body).unwrap();
                let parsed: Value = serde_json::from_slice(&body).unwrap();
                received.push(parsed);

                let resp = r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#;
                let http = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                );
                stream.write_all(http.as_bytes()).unwrap();
            }
            received
        });
        (port, handle)
    }

    #[test]
    fn rpc_client_sends_register_push_toast_and_remove() {
        let (port, handle) = mock_server(4);
        let cfg = RpcConfig {
            port,
            token: "test-secret-token".into(),
        };

        let r1 = send_rpc(
            &cfg,
            "isleit.registerPlugin",
            json!({"id": PLUGIN_ID, "name": PLUGIN_NAME, "accent": ACCENT_HEX}),
        )
        .unwrap();
        assert_eq!(r1["result"]["ok"], true);

        send_rpc(
            &cfg,
            "isleit.pushWidget",
            json!({"id": PLUGIN_ID, "title": PLUGIN_NAME, "value": "Armed", "sub": "LG TV", "pulse": false}),
        )
        .unwrap();

        send_rpc(
            &cfg,
            "isleit.toast",
            json!({"title": "INFRAREDit", "value": "LG TV · Power", "duration_ms": 2200}),
        )
        .unwrap();

        send_rpc(&cfg, "isleit.removeWidget", json!({"id": PLUGIN_ID})).unwrap();

        let requests = handle.join().unwrap();
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[0]["method"], "isleit.registerPlugin");
        assert_eq!(requests[0]["params"]["token"], "test-secret-token");
        assert_eq!(requests[0]["params"]["id"], "infraredit");
        assert_eq!(requests[1]["method"], "isleit.pushWidget");
        assert_eq!(requests[1]["params"]["value"], "Armed");
        assert_eq!(requests[2]["method"], "isleit.toast");
        assert_eq!(requests[3]["method"], "isleit.removeWidget");
    }

    #[test]
    fn rpc_client_fails_fast_when_isleit_not_running() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let unused_port = listener.local_addr().unwrap().port();
        drop(listener);
        let cfg = RpcConfig {
            port: unused_port,
            token: "none".into(),
        };
        let res = send_rpc(&cfg, "isleit.toast", json!({"title": "test"}));
        assert!(res.is_err());
    }
}
