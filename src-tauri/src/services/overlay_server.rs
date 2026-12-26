//! Serves the OBS 560x240 overlay, OBS Dock control panel, and Stream Deck
//! control endpoints strictly on 127.0.0.1.
//!
//! Security model:
//! - Loopback-only bind (`127.0.0.1`).
//! - DNS-rebinding guard (`is_loopback_host`) on every request.
//! - NO open CORS (`Access-Control-Allow-Origin` is never set to `*`).
//! - Overlay (`/`, `/overlay`, `/state.json`, `/fonts/*`) is public read-only on localhost
//!   and NEVER exposes tokens or private URLs.
//! - Dock (`/dock`, `/api/dock/*`) and Stream Deck (`/control/*`) require a 256-bit
//!   control token verified in constant time via `X-Stage-Token` header or `?token=` query.

use std::{sync::Arc, time::Duration};

use anyhow::Result;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::timeout,
};

use crate::{app::AppContext, models::LogLevel};

const OVERLAY_HTML: &str = include_str!("../scripts/overlay.html");
const DOCK_HTML: &str = include_str!("../scripts/dock.html");
const RETROSPECTIVA_HTML: &str = include_str!("../scripts/retrospectiva.html");

const FONT_MONTSERRAT_500_LATIN: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-500-latin.woff2");
const FONT_MONTSERRAT_500_EXT: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-500-latin-ext.woff2");
const FONT_MONTSERRAT_600_LATIN: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-600-latin.woff2");
const FONT_MONTSERRAT_600_EXT: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-600-latin-ext.woff2");
const FONT_MONTSERRAT_700_LATIN: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-700-latin.woff2");
const FONT_MONTSERRAT_700_EXT: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-700-latin-ext.woff2");
const FONT_MONTSERRAT_800_LATIN: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-800-latin.woff2");
const FONT_MONTSERRAT_800_EXT: &[u8] =
    include_bytes!("../../assets/fonts/montserrat-800-latin-ext.woff2");

const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024;

/// Constant-time byte comparison to prevent timing side-channels on token checks.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Accept loop. Runs until the task is aborted (settings change or shutdown).
pub async fn serve(context: Arc<AppContext>, port: u16) {
    let mut attempt = 0;
    let listener = loop {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => break listener,
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && attempt < 10 => {
                attempt += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(error) => {
                context
                    .add_log(
                        LogLevel::Warn,
                        format!("Servidor local (Overlay/Dock/Stream Deck) não iniciou na porta {port}: {error}."),
                    )
                    .await;
                if error.kind() == std::io::ErrorKind::AddrInUse {
                    context.report_overlay_port_busy(port).await;
                }
                return;
            }
        }
    };

    context
        .add_log(
            LogLevel::Info,
            format!(
                "Overlay OBS ativo em http://127.0.0.1:{port}/ (Dock e Stream Deck protegidos por token)."
            ),
        )
        .await;

    let slots = Arc::new(Semaphore::new(24));

    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
        };
        let Ok(permit) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        let connection_context = Arc::clone(&context);
        tokio::spawn(async move {
            let _ = handle_connection(connection_context, stream, port).await;
            drop(permit);
        });
    }
}

async fn handle_connection(
    context: Arc<AppContext>,
    mut stream: TcpStream,
    port: u16,
) -> Result<()> {
    let request = match timeout(Duration::from_secs(5), read_request(&mut stream)).await {
        Ok(Ok(Some(request))) => request,
        _ => return Ok(()),
    };

    // DNS-rebinding guard: reject any Host header not explicitly targeting loopback.
    if !is_loopback_host(request.host.as_deref(), port) {
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden",
        )
        .await;
    }

    // Reject cross-origin browser requests carrying an untrusted Origin header.
    if let Some(origin) = request.origin.as_deref() {
        if !is_loopback_origin(origin, port) {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain; charset=utf-8",
                b"Forbidden origin",
            )
            .await;
        }
    }

    let (path, query) = request
        .target
        .split_once('?')
        .unwrap_or((request.target.as_str(), ""));

    // Public read-only overlay & embedded fonts
    if request.method == "GET" {
        match path {
            "/" | "/index.html" | "/overlay" => {
                return write_response(
                    &mut stream,
                    "200 OK",
                    "text/html; charset=utf-8",
                    OVERLAY_HTML.as_bytes(),
                )
                .await;
            }
            "/state" | "/state.json" => {
                let state = context.overlay_state().await;
                let body = serde_json::to_vec(&state)?;
                return write_response(
                    &mut stream,
                    "200 OK",
                    "application/json; charset=utf-8",
                    &body,
                )
                .await;
            }
            "/retrospectiva" | "/retrospectiva/" => {
                return write_response(
                    &mut stream,
                    "200 OK",
                    "text/html; charset=utf-8",
                    RETROSPECTIVA_HTML.as_bytes(),
                )
                .await;
            }
            "/retrospectiva.json" => {
                let retro = context.retrospective_overlay_state().await;
                let body = serde_json::to_vec(&retro)?;
                return write_response(
                    &mut stream,
                    "200 OK",
                    "application/json; charset=utf-8",
                    &body,
                )
                .await;
            }
            "/fonts/montserrat-500-latin.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_500_LATIN).await;
            }
            "/fonts/montserrat-500-latin-ext.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_500_EXT).await;
            }
            "/fonts/montserrat-600-latin.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_600_LATIN).await;
            }
            "/fonts/montserrat-600-latin-ext.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_600_EXT).await;
            }
            "/fonts/montserrat-700-latin.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_700_LATIN).await;
            }
            "/fonts/montserrat-700-latin-ext.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_700_EXT).await;
            }
            "/fonts/montserrat-800-latin.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_800_LATIN).await;
            }
            "/fonts/montserrat-800-latin-ext.woff2" => {
                return write_font(&mut stream, FONT_MONTSERRAT_800_EXT).await;
            }
            _ => {}
        }
    }

    // Protected routes: OBS Dock & Stream Deck require valid token.
    let provided_token = request
        .stage_token
        .as_deref()
        .map(str::to_string)
        .or_else(|| query_param(query, "token"))
        .unwrap_or_default();

    let authorized = context.verify_control_token(&provided_token).await;

    if path == "/dock" {
        if !authorized {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain; charset=utf-8",
                b"Token invalido ou ausente. Copie a URL do Dock na aba Overlay & Dock do app.",
            )
            .await;
        }
        return write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            DOCK_HTML.as_bytes(),
        )
        .await;
    }

    if path == "/api/dock/state" && request.method == "GET" {
        if !authorized {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"unauthorized"}"#,
            )
            .await;
        }
        let body = context.dock_state_json().await?;
        return write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            body.as_bytes(),
        )
        .await;
    }

    if path == "/api/dock/action" && request.method == "POST" {
        if !authorized {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"unauthorized"}"#,
            )
            .await;
        }
        let parsed: serde_json::Value =
            serde_json::from_slice(&request.body).unwrap_or(serde_json::Value::Null);
        let action = parsed["action"].as_str().unwrap_or("");
        let payload = parsed.get("payload").cloned().unwrap_or(serde_json::json!({}));
        let result = context.handle_dock_action(action, &payload).await;
        let body = serde_json::to_vec(&result)?;
        return write_response(
            &mut stream,
            if result.ok { "200 OK" } else { "400 Bad Request" },
            "application/json; charset=utf-8",
            &body,
        )
        .await;
    }

    if path == "/api/dock/search" && request.method == "POST" {
        if !authorized {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"unauthorized"}"#,
            )
            .await;
        }
        let parsed: serde_json::Value =
            serde_json::from_slice(&request.body).unwrap_or(serde_json::Value::Null);
        let query = parsed["query"].as_str().unwrap_or("").trim();
        let body = match context.search_apple_music(query).await {
            Ok(result) => serde_json::to_vec(&result)?,
            Err(error) => serde_json::to_vec(&serde_json::json!({
                "query": query,
                "matches": [],
                "error": error.to_string()
            }))?,
        };
        return write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            &body,
        )
        .await;
    }

    if let Some(command) = path.strip_prefix("/control/") {
        if request.method != "GET" && request.method != "POST" {
            return write_response(
                &mut stream,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"Method not allowed",
            )
            .await;
        }
        if !authorized {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"token invalido"}"#,
            )
            .await;
        }
        let result = context.handle_stream_deck_command(command).await;
        let status = if result.ok {
            "200 OK"
        } else if result.message.contains("desconhecido") {
            "404 Not Found"
        } else {
            "400 Bad Request"
        };
        let body = serde_json::to_vec(&result)?;
        return write_response(&mut stream, status, "application/json; charset=utf-8", &body).await;
    }

    write_response(
        &mut stream,
        "404 Not Found",
        "text/plain; charset=utf-8",
        b"Not found",
    )
    .await
}

struct Request {
    method: String,
    target: String,
    host: Option<String>,
    origin: Option<String>,
    stage_token: Option<String>,
    body: Vec<u8>,
}

fn is_loopback_host(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host else {
        return false;
    };
    let host = host.trim().to_ascii_lowercase();
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
    ]
    .contains(&host)
}

fn is_loopback_origin(origin: &str, port: u16) -> bool {
    let lower = origin.trim().to_ascii_lowercase();
    lower == format!("http://127.0.0.1:{port}")
        || lower == format!("http://localhost:{port}")
        || lower == "http://tauri.localhost"
        || lower == "https://tauri.localhost"
        || lower == "tauri://localhost"
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            Some(percent_decode(v))
        } else {
            None
        }
    })
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn read_request(stream: &mut TcpStream) -> Result<Option<Request>> {
    let mut buffer = Vec::with_capacity(2048);
    let mut chunk = [0_u8; 1024];
    let mut header_end = None;

    while header_end.is_none() {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos + 4);
            break;
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Ok(None);
        }
    }

    let header_end = header_end.unwrap_or(buffer.len());
    let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = header_text.lines();
    let Some(request_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_ascii_uppercase();
    let target = parts.next().unwrap_or("/").to_string();

    if !matches!(method.as_str(), "GET" | "POST") {
        return Ok(None);
    }

    let mut host = None;
    let mut origin = None;
    let mut stage_token = None;
    let mut content_length: usize = 0;

    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let key = name.trim().to_ascii_lowercase();
        let val = value.trim();
        match key.as_str() {
            "host" => host = Some(val.to_string()),
            "origin" => origin = Some(val.to_string()),
            "x-stage-token" => stage_token = Some(val.to_string()),
            "content-length" => {
                content_length = val.parse::<usize>().unwrap_or(0).min(MAX_BODY_BYTES);
            }
            _ => {}
        }
    }

    let mut body = buffer[header_end..].to_vec();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let to_read = remaining.min(chunk.len());
        let read = stream.read(&mut chunk[..to_read]).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);

    Ok(Some(Request {
        method,
        target,
        host,
        origin,
        stage_token,
        body,
    }))
}

async fn write_font(stream: &mut TcpStream, font: &[u8]) -> Result<()> {
    write_response(stream, "200 OK", "font/woff2", font).await
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store, max-age=0\r\n\
         Referrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_requests_addressed_to_loopback() {
        assert!(is_loopback_host(Some("127.0.0.1:4747"), 4747));
        assert!(is_loopback_host(Some("localhost:4747"), 4747));
        assert!(is_loopback_host(Some("LOCALHOST:4747"), 4747));
        assert!(!is_loopback_host(Some("evil.example:4747"), 4747));
        assert!(!is_loopback_host(Some("127.0.0.1:9999"), 4747));
        assert!(!is_loopback_host(None, 4747));
    }

    #[test]
    fn rejects_external_origins_and_validates_tokens_constant_time() {
        assert!(is_loopback_origin("http://127.0.0.1:4747", 4747));
        assert!(!is_loopback_origin("https://evil.example", 4747));

        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"", b""));
    }

    #[tokio::test]
    async fn response_headers_omit_open_cors_and_enforce_security_headers() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let req = read_request(&mut sock).await.unwrap().unwrap();
            assert_eq!(req.method, "POST");
            assert_eq!(req.stage_token.as_deref(), Some("tok_abc"));
            assert_eq!(req.host.as_deref(), Some("127.0.0.1:4747"));
            write_response(&mut sock, "200 OK", "application/json; charset=utf-8", br#"{"ok":true}"#)
                .await
                .unwrap();
        });

        let mut client = TcpStream::connect(addr).await.unwrap();
        client
            .write_all(
                b"POST /control/skip HTTP/1.1\r\nHost: 127.0.0.1:4747\r\nX-Stage-Token: tok_abc\r\nContent-Length: 0\r\n\r\n",
            )
            .await
            .unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        server_task.await.unwrap();

        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 200 OK"));
        assert!(!text.to_ascii_lowercase().contains("access-control-allow-origin"));
        assert!(text.contains("Referrer-Policy: no-referrer"));
        assert!(text.contains("X-Content-Type-Options: nosniff"));
        assert!(text.contains("Cache-Control: no-store"));
    }

    #[test]
    fn query_param_extracts_and_decodes_token() {
        assert_eq!(
            query_param("style=cena&token=abc123%2Bdef", "token"),
            Some("abc123+def".to_string())
        );
        assert_eq!(query_param("style=cena", "token"), None);
    }
}
