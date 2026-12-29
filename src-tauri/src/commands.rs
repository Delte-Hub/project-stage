use std::sync::Arc;

use tauri::State;

use crate::{
    app::AppContext,
    models::{
        ApproveRequestPayload, AuthSlot, ManualRequestPayload, OpenTrackPayload,
        SaveSettingsPayload,
    },
};

#[tauri::command]
pub async fn bootstrap_app(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    // The UI asking for state means it loaded: a fresh update has proven
    // itself.
    context.note_ui_loaded();
    Ok(context.snapshot().await)
}

#[tauri::command]
pub async fn save_settings(
    payload: SaveSettingsPayload,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .save_settings(payload)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn connect_bot(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .connect_bot()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn disconnect_bot(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .disconnect_bot()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn enqueue_manual_request(
    payload: ManualRequestPayload,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context
        .enqueue_manual_request(&payload.requested_by, &payload.query)
        .await)
}

#[tauri::command]
pub async fn remove_request(
    id: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.remove_request(&id).await)
}

#[tauri::command]
pub async fn clear_queue(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.clear_queue().await)
}

#[tauri::command]
pub async fn search_apple_music(
    query: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::SearchResult, String> {
    context
        .search_apple_music(&query)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn open_track(
    payload: OpenTrackPayload,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.open_track(payload).await)
}

#[tauri::command]
pub async fn run_probe(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::ProbeResult, String> {
    context
        .run_probe_once()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn dispatch_next_request(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .dispatch_next_request()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn approve_request(
    payload: ApproveRequestPayload,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .approve_request(payload)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn send_request_to_manual_review(
    id: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .send_request_to_manual_review(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn export_diagnostics(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.export_diagnostics().await)
}

#[tauri::command]
pub async fn reveal_data_folder(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.reveal_data_folder().await)
}

#[tauri::command]
pub async fn import_legacy_state(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.import_legacy_state().await)
}

#[tauri::command]
pub async fn open_overlay_preview(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    let port = context.current_settings().await.overlay.port;
    match crate::services::window_shell::open_overlay_preview(port) {
        Ok(()) => Ok(crate::models::CommandResult::ok(format!(
            "Opened the overlay preview at http://127.0.0.1:{port}/"
        ))),
        Err(error) => Ok(crate::models::CommandResult::error(error.to_string())),
    }
}

#[tauri::command]
pub async fn check_for_updates(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .check_for_updates()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn install_update(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.install_update().await)
}

#[tauri::command]
pub async fn player_bridge_report(
    payload: serde_json::Value,
    context: State<'_, Arc<AppContext>>,
) -> Result<(), String> {
    context.player_bridge.handle_report(payload).await;
    Ok(())
}

#[tauri::command]
pub fn player_show(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let window = app
        .get_webview_window(crate::services::player_bridge::PLAYER_WINDOW_LABEL)
        .ok_or_else(|| "The player window is not available.".to_string())?;
    crate::services::player_bridge::set_player_rendering(&window, true);
    window.show().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn player_hide(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let window = app
        .get_webview_window(crate::services::player_bridge::PLAYER_WINDOW_LABEL)
        .ok_or_else(|| "The player window is not available.".to_string())?;
    window.hide().map_err(|error| error.to_string())?;
    crate::services::player_bridge::set_player_rendering(&window, false);
    Ok(())
}

#[tauri::command]
pub fn window_minimize(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn window_toggle_maximize(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.is_maximized().map_err(|error| error.to_string())? {
        window.unmaximize().map_err(|error| error.to_string())
    } else {
        window.maximize().map_err(|error| error.to_string())
    }
}

#[tauri::command]
pub fn window_close(window: tauri::WebviewWindow) -> Result<(), String> {
    window.close().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn window_start_drag(window: tauri::WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn begin_twitch_sign_in(
    slot: AuthSlot,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .begin_sign_in(slot)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn cancel_twitch_sign_in(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.cancel_sign_in().await)
}

#[tauri::command]
pub async fn open_twitch_sign_in_page(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.open_sign_in_page().await)
}

#[tauri::command]
pub async fn sign_out_twitch(
    slot: AuthSlot,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .sign_out(slot)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn dismiss_alert(
    id: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.dismiss_alert(&id).await)
}

#[tauri::command]
pub async fn report_problem(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.report_problem().await)
}

#[tauri::command]
pub async fn player_control(
    op: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::CommandResult, String> {
    Ok(context.player_control(&op).await)
}

#[tauri::command]
pub async fn listen_start(
    channel: String,
    offset_ms: i64,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.listen_start(&channel, offset_ms).await)
}

#[tauri::command]
pub async fn listen_stop(
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.listen_stop().await)
}

#[tauri::command]
pub async fn listen_set_offset(
    offset_ms: i64,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.listen_set_offset(offset_ms).await)
}

#[tauri::command]
pub async fn save_pixgg_widget_url(
    url: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .save_pixgg_widget_url(&url)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn approve_paid_request(
    id: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    context
        .approve_paid_request(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn dismiss_paid_request(
    id: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.dismiss_paid_request(&id).await)
}

#[tauri::command]
pub async fn set_requests_open(
    open: bool,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.set_requests_open(open).await)
}

#[tauri::command]
pub async fn block_track(
    id: Option<String>,
    title: String,
    artist: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.block_track(id, title, artist).await)
}

#[tauri::command]
pub async fn unblock_track(
    index: usize,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.unblock_track(index).await)
}

#[tauri::command]
pub async fn block_artist(
    artist: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.block_artist(artist).await)
}

#[tauri::command]
pub async fn unblock_artist(
    artist: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context.unblock_artist(artist).await)
}

#[tauri::command]
pub async fn get_history(
    search: Option<String>,
    origin: Option<crate::models::RequestOrigin>,
    limit: Option<usize>,
    context: State<'_, Arc<AppContext>>,
) -> Result<Vec<crate::models::HistoryEntry>, String> {
    Ok(context
        .get_history(search.as_deref().unwrap_or(""), origin, limit.unwrap_or(100))
        .await)
}

#[tauri::command]
pub async fn get_ranking(
    year: Option<i32>,
    month: Option<u32>,
    limit: Option<usize>,
    context: State<'_, Arc<AppContext>>,
) -> Result<Vec<crate::models::RankingRow>, String> {
    Ok(context.get_ranking(year, month, limit.unwrap_or(30)).await)
}

#[tauri::command]
pub async fn get_retrospective(
    kind: String,
    year: i32,
    month: Option<u32>,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::RetrospectiveReport, String> {
    Ok(context.get_retrospective(&kind, year, month).await)
}

#[tauri::command]
pub async fn get_control_token(
    context: State<'_, Arc<AppContext>>,
) -> Result<String, String> {
    Ok(context.get_control_token().await)
}

#[tauri::command]
pub async fn regenerate_control_token(
    context: State<'_, Arc<AppContext>>,
) -> Result<String, String> {
    context
        .regenerate_control_token()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn set_retrospective_overlay(
    visible: bool,
    kind: String,
    year: i32,
    month: Option<u32>,
    context: State<'_, Arc<AppContext>>,
) -> Result<crate::models::AppState, String> {
    Ok(context
        .set_retrospective_overlay(visible, &kind, year, month)
        .await)
}

#[tauri::command]
pub async fn fetch_artwork_data_url(
    url: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<Option<String>, String> {
    use base64::Engine;

    let parsed = match reqwest::Url::parse(url.trim()) {
        Ok(u) => u,
        Err(_) => return Ok(None),
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let allowed_host = host == "mzstatic.com"
        || host.ends_with(".mzstatic.com")
        || host == "static-cdn.jtvnw.net";
    if parsed.scheme() != "https" || !allowed_host {
        return Ok(None);
    }

    let resp = match context.http.get(parsed).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(None),
    };
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .split(';')
        .next()
        .unwrap_or("image/jpeg")
        .trim()
        .to_string();
    if !content_type.starts_with("image/") {
        return Ok(None);
    }
    let bytes = match resp.bytes().await {
        Ok(b) if !b.is_empty() && b.len() <= 2 * 1024 * 1024 => b,
        _ => return Ok(None),
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(Some(format!("data:{content_type};base64,{b64}")))
}

#[tauri::command]
pub async fn save_retrospective_png(
    year: i32,
    month: Option<u32>,
    png_data_url: String,
    context: State<'_, Arc<AppContext>>,
) -> Result<String, String> {
    let base_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| {
            context
                .storage
                .data_dir
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| context.storage.data_dir.clone())
        });

    let saved_path =
        write_retrospective_png_to_dir(&base_dir, year, month, &png_data_url)?;
    if let Some(folder) = saved_path.parent() {
        let _ = crate::services::window_shell::reveal_directory(folder);
    }
    Ok(saved_path.display().to_string())
}

fn month_folder_pt(month: u32) -> &'static str {
    match month {
        1 => "01 - Janeiro",
        2 => "02 - Fevereiro",
        3 => "03 - Março",
        4 => "04 - Abril",
        5 => "05 - Maio",
        6 => "06 - Junho",
        7 => "07 - Julho",
        8 => "08 - Agosto",
        9 => "09 - Setembro",
        10 => "10 - Outubro",
        11 => "11 - Novembro",
        12 => "12 - Dezembro",
        _ => "00 - Geral",
    }
}

pub(crate) fn write_retrospective_png_to_dir(
    base_dir: &std::path::Path,
    year: i32,
    month: Option<u32>,
    png_data_url: &str,
) -> Result<std::path::PathBuf, String> {
    use base64::Engine;
    use std::io::Write;

    let year = year.clamp(2000, 2100);
    let b64 = png_data_url
        .trim()
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(png_data_url.trim());
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|_| "Imagem PNG inválida.".to_string())?;
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 8 || &bytes[..8] != PNG_MAGIC {
        return Err("Conteúdo não é um PNG válido.".to_string());
    }
    if bytes.len() > 15 * 1024 * 1024 {
        return Err("Arquivo PNG excedeu o limite máximo.".to_string());
    }

    let streamer_slug = crate::branding::STREAMER_DISPLAY.to_lowercase();
    let (folder, filename) = if let Some(m) = month.filter(|&m| (1..=12).contains(&m)) {
        (
            base_dir
                .join("Retrospectiva")
                .join(year.to_string())
                .join(month_folder_pt(m)),
            format!("retrospectiva-{streamer_slug}-{year}-{m:02}.png"),
        )
    } else {
        (
            base_dir.join("Retrospectiva").join(year.to_string()),
            format!("retrospectiva-{streamer_slug}-{year}.png"),
        )
    };

    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Não consegui criar a pasta da Retrospectiva: {e}"))?;
    let target = folder.join(filename);
    let temp = target.with_extension("png.tmp");
    {
        let mut f = std::fs::File::create(&temp)
            .map_err(|e| format!("Falha ao gravar PNG: {e}"))?;
        f.write_all(&bytes)
            .map_err(|e| format!("Falha ao escrever PNG: {e}"))?;
        let _ = f.sync_all();
    }
    std::fs::rename(&temp, &target)
        .map_err(|e| format!("Falha ao salvar PNG final: {e}"))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_retrospective_png_in_year_and_month_folder() {
        let dir = std::env::temp_dir().join(format!(
            "project-stage-retro-png-{}",
            uuid::Uuid::new_v4()
        ));
        let tiny_png_b64 = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let saved = write_retrospective_png_to_dir(&dir, 2026, Some(12), tiny_png_b64)
            .expect("should save monthly PNG");
        assert!(saved.exists());
        let normalized = saved.to_string_lossy().replace('\\', "/");
        assert!(normalized.ends_with("/Retrospectiva/2026/12 - Dezembro/retrospectiva-delte-2026-12.png"));

        // Invalid non-PNG payload must be rejected.
        assert!(write_retrospective_png_to_dir(&dir, 2026, Some(12), "bm90LWEtcG5n").is_err());
    }

    #[test]
    fn every_registered_command_is_declared_in_manifest_and_capabilities() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let lib_rs = std::fs::read_to_string(root.join("src/lib.rs")).expect("read lib.rs");
        let build_rs = std::fs::read_to_string(root.join("build.rs")).expect("read build.rs");
        let default_cap: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("capabilities/default.json"))
                .expect("read default.json"),
        )
        .expect("parse default.json");
        let player_cap: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("capabilities/player-bridge.json"))
                .expect("read player-bridge.json"),
        )
        .expect("parse player-bridge.json");

        let handler_block = lib_rs
            .split("tauri::generate_handler![")
            .nth(1)
            .and_then(|s| s.split(']').next())
            .expect("find generate_handler! block");
        let registered: Vec<&str> = handler_block
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        assert!(!registered.is_empty());

        let granted: std::collections::HashSet<String> = default_cap["permissions"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(player_cap["permissions"].as_array().into_iter().flatten())
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();

        for cmd in registered {
            let quoted = format!("\"{cmd}\"");
            assert!(
                build_rs.contains(&quoted),
                "command `{cmd}` missing from src-tauri/build.rs AppManifest"
            );
            let perm = format!("allow-{}", cmd.replace('_', "-"));
            assert!(
                granted.contains(&perm),
                "permission `{perm}` for command `{cmd}` missing from src-tauri/capabilities/"
            );
        }
    }
}
