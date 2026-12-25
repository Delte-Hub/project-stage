//! PixGG live alerts listener (Pusher WebSocket protocol).
//!
//! Security:
//! - The private widget URL is NEVER hardcoded in source code; the streamer
//!   pastes it in Settings and it is stored encrypted via Windows DPAPI.
//! - Only HTTPS URLs on `pixgg.com` (or subdomains) are accepted.
//! - Logs and UI summaries only ever display a masked version of the URL.

use std::time::Duration;

use anyhow::{anyhow, Result};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const PUSHER_WS_URL: &str =
    "wss://ws-sa1.pusher.com/app/399a9858d3575436e989?protocol=7&client=js&version=8.4.0&flash=false";

#[derive(Clone, Debug)]
pub struct PixDonation {
    pub nickname: String,
    pub amount: f64,
    pub message: String,
    pub transaction_id: String,
    pub currency: String,
}

#[derive(Clone, Debug)]
pub enum PixggEvent {
    Status { phase: &'static str, detail: String },
    Donation(PixDonation),
}

/// Validates a private PixGG widget URL and extracts its Pusher channel key.
pub fn extract_widget_key(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("URL do widget PixGG está vazia."));
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| anyhow!("URL do widget PixGG inválida. Cole o link completo https://pixgg.com/..."))?;
    if parsed.scheme() != "https" {
        return Err(anyhow!("A URL do widget PixGG precisa usar HTTPS."));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if host != "pixgg.com" && !host.ends_with(".pixgg.com") {
        return Err(anyhow!("A URL do widget precisa pertencer ao domínio pixgg.com."));
    }

    for (k, v) in parsed.query_pairs() {
        if matches!(k.as_ref(), "key" | "token" | "apiKey" | "api_key" | "widgetKey" | "id") {
            let candidate = v.trim();
            if is_plausible_key(candidate) {
                return Ok(candidate.to_string());
            }
        }
    }

    if let Some(segments) = parsed.path_segments() {
        if let Some(last) = segments.filter(|s| !s.is_empty()).last() {
            if is_plausible_key(last) {
                return Ok(last.to_string());
            }
        }
    }

    Err(anyhow!(
        "Não encontrei a chave do widget nessa URL do PixGG. Copie o link completo do widget de alertas."
    ))
}

fn is_plausible_key(candidate: &str) -> bool {
    let len = candidate.len();
    len >= 8
        && len <= 160
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Returns a redacted representation safe to show in UI/logs (never leaks the key).
pub fn mask_widget_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match extract_widget_key(trimmed) {
        Ok(key) => {
            let suffix: String = key
                .chars()
                .rev()
                .take(4)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            format!("https://pixgg.com/widget/••••••••{suffix}")
        }
        Err(_) => "URL configurada (formato inválido)".to_string(),
    }
}

/// Extracts the song query from a PixGG or Bits message ONLY when it contains
/// the configured request command (e.g. `!sr`).
///
/// For Twitch Bits cheers, leading/inline Cheer tokens like `Cheer100` or
/// `DoodleCheer500` are stripped cleanly so `Cheer100 !sr música` and
/// `!sr música Cheer100` both work naturally.
pub fn extract_paid_request_query(request_command: &str, raw_message: &str, strip_cheer_tokens: bool) -> Option<String> {
    let cmd = request_command.trim().to_ascii_lowercase();
    if cmd.is_empty() {
        return None;
    }

    let tokens: Vec<&str> = raw_message.split_whitespace().collect();
    let cmd_index = tokens
        .iter()
        .position(|token| token.to_ascii_lowercase() == cmd)?;

    let mut query_parts = Vec::new();
    for token in &tokens[cmd_index + 1..] {
        if strip_cheer_tokens && is_cheer_token(token) {
            continue;
        }
        query_parts.push(*token);
    }

    let query = query_parts.join(" ").trim().to_string();
    if query.is_empty() {
        None
    } else {
        Some(query)
    }
}

/// Recognizes Twitch cheer emote tokens like `Cheer100`, `BibleThump50`, `Muxy1000`.
fn is_cheer_token(token: &str) -> bool {
    let trimmed = token.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if trimmed.len() < 4 {
        return false;
    }
    let digit_start = match trimmed.find(|c: char| c.is_ascii_digit()) {
        Some(idx) if idx >= 2 => idx,
        _ => return false,
    };
    let (prefix, digits) = trimmed.split_at(digit_start);
    prefix.chars().all(|c| c.is_ascii_alphabetic())
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && digits.parse::<u32>().is_ok_and(|n| n > 0)
}

/// Runs the supervised PixGG WebSocket loop until the task is aborted.
pub async fn run_listener(widget_url: String, tx: mpsc::UnboundedSender<PixggEvent>) {
    let channel_key = match extract_widget_key(&widget_url) {
        Ok(key) => key,
        Err(error) => {
            let _ = tx.send(PixggEvent::Status {
                phase: "error",
                detail: error.to_string(),
            });
            return;
        }
    };

    let mut attempt: u32 = 0;
    loop {
        let _ = tx.send(PixggEvent::Status {
            phase: "connecting",
            detail: "Conectando ao widget de alertas do PixGG...".to_string(),
        });

        match run_session(&channel_key, &tx).await {
            Ok(()) => {
                attempt = 0;
            }
            Err(error) => {
                attempt = attempt.saturating_add(1);
                let delay = Duration::from_secs(2_u64.saturating_pow(attempt.clamp(1, 5)).min(60));
                let _ = tx.send(PixggEvent::Status {
                    phase: "error",
                    detail: format!(
                        "Conexão PixGG interrompida ({error}). Reconectando em {}s...",
                        delay.as_secs()
                    ),
                });
                tokio::time::sleep(delay).await;
            }
        }
    }
}

async fn run_session(channel_key: &str, tx: &mpsc::UnboundedSender<PixggEvent>) -> Result<()> {
    let (mut socket, _) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(PUSHER_WS_URL),
    )
    .await
    .map_err(|_| anyhow!("tempo esgotado ao conectar"))??;

    while let Some(frame) = socket.next().await {
        let Message::Text(text) = frame? else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text.as_str()) else {
            continue;
        };
        let event = value["event"].as_str().unwrap_or("");
        match event {
            "pusher:connection_established" => {
                let subscribe = serde_json::json!({
                    "event": "pusher:subscribe",
                    "data": { "channel": channel_key }
                });
                socket.send(Message::Text(subscribe.to_string().into())).await?;
            }
            "pusher_internal:subscription_succeeded" => {
                let _ = tx.send(PixggEvent::Status {
                    phase: "live",
                    detail: "Escutando alertas do PixGG em tempo real.".to_string(),
                });
            }
            "pusher:ping" => {
                socket
                    .send(Message::Text(r#"{"event":"pusher:pong","data":{}}"#.into()))
                    .await?;
            }
            "messages" | "donation" | "alert" => {
                if let Some(donation) = parse_donation(&value["data"]) {
                    let _ = tx.send(PixggEvent::Donation(donation));
                }
            }
            _ => {}
        }
    }
    Err(anyhow!("conexão fechada pelo servidor"))
}

pub fn parse_donation(data: &serde_json::Value) -> Option<PixDonation> {
    let payload = if let Some(text) = data.as_str() {
        serde_json::from_str(text).ok()?
    } else {
        data.clone()
    };
    if payload.get("showAlert").and_then(|v| v.as_bool()) == Some(false) {
        return None;
    }
    let amount = payload
        .get("TotalAmount")
        .or_else(|| payload.get("amount"))
        .and_then(|v| {
            v.as_f64().or_else(|| {
                v.as_str()
                    .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
            })
        })?;
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let nickname = payload
        .get("DonatorNickname")
        .or_else(|| payload.get("nickname"))
        .and_then(|v| v.as_str())
        .unwrap_or("Apoiador")
        .trim()
        .to_string();
    let message = payload
        .get("DonatorMessage")
        .or_else(|| payload.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let transaction_id = payload
        .get("TransactionId")
        .or_else(|| payload.get("id"))
        .map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let currency = payload
        .get("Currency")
        .or_else(|| payload.get("currency"))
        .and_then(|v| v.as_str())
        .unwrap_or("BRL")
        .to_string();

    Some(PixDonation {
        nickname: if nickname.is_empty() {
            "Apoiador".to_string()
        } else {
            nickname
        },
        amount,
        message,
        transaction_id,
        currency,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_key_only_from_https_pixgg_urls() {
        assert_eq!(
            extract_widget_key("https://pixgg.com/alerts/abc123456789").unwrap(),
            "abc123456789"
        );
        assert_eq!(
            extract_widget_key("https://app.pixgg.com/widget?token=secretKey9876").unwrap(),
            "secretKey9876"
        );
        assert!(extract_widget_key("http://pixgg.com/alerts/abc123456789").is_err());
        assert!(extract_widget_key("https://evil.example/alerts/abc123456789").is_err());
    }

    #[test]
    fn masks_widget_url_without_leaking_key() {
        let masked = mask_widget_url("https://pixgg.com/alerts/supersecretkey9876");
        assert!(!masked.contains("supersecret"));
        assert!(masked.ends_with("9876"));
    }

    #[test]
    fn paid_query_requires_sr_command() {
        assert_eq!(
            extract_paid_request_query("!sr", "Oi Delte! !sr Supernova aespa", false),
            Some("Supernova aespa".to_string())
        );
        assert_eq!(
            extract_paid_request_query("!sr", "Adorei a live, obrigado!", false),
            None
        );
        assert_eq!(
            extract_paid_request_query("!sr", "Cheer100 !sr Magnetic ILLIT", true),
            Some("Magnetic ILLIT".to_string())
        );
        assert_eq!(
            extract_paid_request_query("!sr", "!sr Whiplash aespa Cheer250", true),
            Some("Whiplash aespa".to_string())
        );
        assert_eq!(
            extract_paid_request_query("!sr", "Cheer500 muito bom!", true),
            None
        );
    }

    #[test]
    fn parses_pixgg_pusher_payload() {
        let raw = serde_json::json!(r#"{"DonatorNickname":"Luna","TotalAmount":"12,50","DonatorMessage":"!sr Supernova aespa","TransactionId":"tx-42","Currency":"BRL","showAlert":true}"#);
        let donation = parse_donation(&raw).unwrap();
        assert_eq!(donation.nickname, "Luna");
        assert!((donation.amount - 12.5).abs() < 0.001);
        assert_eq!(donation.transaction_id, "tx-42");
    }
}
