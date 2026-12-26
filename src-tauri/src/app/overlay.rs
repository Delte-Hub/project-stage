//! The OBS overlay server and the state it renders.

use crate::services::update_guard;

use super::*;

impl AppContext {
    /// Starts, stops, or rebinds the overlay server to match current settings.
    pub async fn sync_overlay_server(self: &Arc<Self>) {
        let settings = self.current_settings().await.overlay;
        let mut task = self.overlay_task.lock().await;

        let already_correct = matches!(task.as_ref(), Some((port, _)) if *port == settings.port)
            && settings.enabled;
        if already_correct {
            return;
        }

        if let Some((_, handle)) = task.take() {
            handle.abort();
        }

        if !settings.enabled {
            return;
        }

        let server_context = Arc::clone(self);
        let port = settings.port;
        let handle = tauri::async_runtime::spawn(async move {
            overlay_server::serve(server_context, port).await;
        });
        *task = Some((port, handle));
    }

    /// The overlay's port is taken. Right after an update that is almost
    /// always the previous version still holding it (versions before 0.6.1
    /// passed their sockets on to the version they started), so restart once
    /// to shake it loose. Otherwise, say so plainly.
    /// `overlay_port_busy` behind a boxed future: it can restart the overlay
    /// server, which can call it again, and the compiler can't prove such a
    /// future is `Send` without this break in the cycle.
    pub fn report_overlay_port_busy(
        self: &Arc<Self>,
        port: u16,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        let context = Arc::clone(self);
        Box::pin(async move { context.overlay_port_busy(port).await })
    }

    async fn overlay_port_busy(self: &Arc<Self>, port: u16) {
        let version = self.handle.package_info().version.to_string();
        let relaunched = std::env::args().any(|arg| arg == update_guard::RELAUNCHED_FLAG);
        let layout = update_guard::Layout::current();
        let just_updated = layout
            .as_ref()
            .is_ok_and(|layout| update_guard::first_run_after_update(layout, &version));

        if just_updated && !relaunched {
            if let Ok(layout) = layout {
                self.add_log(
                    LogLevel::Info,
                    format!(
                        "A versão anterior ainda está usando a porta {port} do overlay; reiniciando {} uma vez para liberá-la.",
                        crate::branding::APP_NAME
                    ),
                )
                .await;
                let context = Arc::clone(self);
                tauri::async_runtime::spawn(async move {
                    // Restarting before the update proves itself would look
                    // like a crash to the rollback watchdog.
                    let healthy = tauri::async_runtime::spawn_blocking(move || {
                        update_guard::wait_until_healthy(&layout, std::time::Duration::from_secs(180))
                    })
                    .await
                    .unwrap_or(false);
                    if !healthy {
                        return;
                    }
                    // Give the watchdog a moment to see it and step down.
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    context.restart_when_port_free(port).await;
                });
                return;
            }
        }

        self.raise_alert(crate::models::Alert {
            id: "overlay-port".into(),
            tone: crate::models::AlertTone::Warn,
            title: "Não foi possível iniciar o servidor do overlay OBS".into(),
            detail: format!(
                "A porta {port} está em uso. Feche e reabra {}; se continuar, escolha outra porta na aba Overlay & OBS.",
                crate::branding::APP_NAME
            ),
            action: None,
        })
        .await;
    }

    /// Hands off to a helper that starts the app again once nothing holds
    /// the overlay's port, then exits.
    async fn restart_when_port_free(self: &Arc<Self>, port: u16) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        self.release_network_for_restart().await;
        self.flush_pending_state().await;
        match update_guard::spawn_clean(&exe, &[update_guard::RELAUNCH_FLAG, &port.to_string()]) {
            Ok(_) => self.handle.exit(0),
            Err(error) => {
                self.add_log(
                    LogLevel::Warn,
                    format!("Não foi possível reiniciar {}: {error}", crate::branding::APP_NAME),
                )
                .await;
                self.sync_overlay_server().await;
            }
        }
    }

    /// Snapshot for the OBS overlay: what is playing, who asked for it, and
    /// what is queued behind it.
    pub async fn overlay_state(&self) -> OverlayState {
        let persisted = self.persisted.read().await;
        let runtime = self.runtime.read().await;
        let probe = &runtime.probe;
        let settings = &persisted.settings.overlay;

        // Paused and loading still count as "there is a current track". Only
        // strictly-playing would blink the overlay off during every track
        // change, when the player briefly reports something else.
        let playing = !probe.title.is_empty()
            && ["playing", "paused", "loading"]
                .iter()
                .any(|state| probe.status.eq_ignore_ascii_case(state));

        let request = current_request(&runtime);
        let paused = playing && !probe.status.eq_ignore_ascii_case("playing");

        let mut queue_items: Vec<OverlayQueueItem> = persisted
            .queue
            .iter()
            .take(settings.queue_count.clamp(1, 10) as usize)
            .map(|item| OverlayQueueItem {
                title: item
                    .track
                    .as_ref()
                    .map(|track| track.title.clone())
                    .unwrap_or_else(|| item.query.clone()),
                artist: item
                    .track
                    .as_ref()
                    .map(|track| track.artist_name.clone())
                    .unwrap_or_default(),
                requested_by: item.requested_by.clone(),
                requested_by_avatar: None,
                source: item.source.clone(),
                tier: item.tier,
            })
            .collect();

        let hint = settings.show_hint.then(|| {
            request_hint(
                &persisted.settings,
                runtime.channel_points_status.phase == crate::models::ChannelPointsPhase::Live,
            )
        });

        let requested_with_points = request
            .as_ref()
            .is_some_and(|request| request.source == "channel-points");
        let source = request
            .as_ref()
            .map(|r| r.source.clone())
            .unwrap_or_default();
        let tier = request
            .as_ref()
            .map(|r| r.tier)
            .unwrap_or(crate::models::QueueTier::Normal);
        let paid_amount_label = request.as_ref().and_then(|r| r.paid_amount_label.clone());
        let requests_open = persisted.settings.request_limits.requests_open;
        let requested_by = request.map(|request| request.requested_by);
        let title = probe.title.clone();
        let artist = probe.artist.clone();
        let album = probe.album.clone();
        let artwork_url = probe.artwork_url.clone();
        let position_ms = current_position(probe, chrono::Utc::now());
        let duration_ms = probe.duration_ms;
        let show_queue = settings.show_queue;
        let art_colors = settings.art_colors;
        let show_while_paused = settings.show_while_paused;
        let pop_up_seconds = settings.pop_up_seconds;

        // Release read locks before any async Twitch Helix avatar lookup.
        drop(runtime);
        drop(persisted);

        let requested_by_avatar = match requested_by.as_deref() {
            Some(login) if !source.is_empty() && source != "playlist" => {
                self.resolve_twitch_avatar(login).await
            }
            _ => None,
        };
        for item in &mut queue_items {
            if !item.requested_by.is_empty() && item.source != "playlist" {
                item.requested_by_avatar = self.resolve_twitch_avatar(&item.requested_by).await;
            }
        }

        OverlayState {
            playing,
            paused,
            title,
            artist,
            album,
            artwork_url,
            requested_with_points,
            source,
            tier,
            paid_amount_label,
            requests_open,
            requested_by,
            requested_by_avatar,
            position_ms,
            duration_ms,
            show_queue,
            queue: queue_items,
            hint,
            art_colors,
            show_while_paused,
            pop_up_seconds,
        }
    }

    /// Resolves and caches a Twitch user's `profile_image_url` via
    /// `GET https://api.twitch.tv/helix/users?login=<name>`.
    /// Returns `None` without caching when the app has no Twitch token yet.
    pub async fn resolve_twitch_avatar(&self, raw_login: &str) -> Option<String> {
        let login = normalize_twitch_login(raw_login)?;
        if let Some(cached) = self.twitch_avatar_cache.read().await.get(&login) {
            return cached.clone();
        }

        let client_id = self.effective_twitch_client_id().await?;
        let token = match self.access_token(crate::models::AuthSlot::Broadcaster).await {
            Ok(token) => token,
            Err(_) => self.access_token(crate::models::AuthSlot::Bot).await.ok()?,
        };

        let fetched = fetch_twitch_avatar_from_helix(&self.http, &client_id, &token, &login).await;
        if let Some(url_opt) = fetched {
            self.twitch_avatar_cache
                .write()
                .await
                .insert(login, url_opt.clone());
            url_opt
        } else {
            None
        }
    }

    /// Current state for the OBS `/retrospectiva` browser source.
    pub async fn retrospective_overlay_state(&self) -> crate::models::RetrospectiveOverlayState {
        self.retrospective_overlay.read().await.clone()
    }

    /// Shows or hides the monthly/annual retrospective card on `/retrospectiva`.
    pub async fn set_retrospective_overlay(
        &self,
        visible: bool,
        kind: &str,
        year: i32,
        month: Option<u32>,
    ) -> AppState {
        let report = self.get_retrospective(kind, year, month).await;
        {
            let mut slot = self.retrospective_overlay.write().await;
            slot.visible = visible;
            slot.report = report;
        }
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn verify_control_token(&self, provided: &str) -> bool {
        let expected = self.persisted.read().await.secrets.control_token.clone();
        overlay_server::constant_time_eq(provided.as_bytes(), expected.as_bytes())
    }

    pub async fn get_control_token(&self) -> String {
        self.persisted.read().await.secrets.control_token.clone()
    }

    pub async fn regenerate_control_token(&self) -> Result<String> {
        let next = crate::services::settings_store::generate_control_token();
        {
            let mut persisted = self.persisted.write().await;
            persisted.secrets.control_token = next.clone();
        }
        self.save_persisted().await?;
        self.add_log(
            LogLevel::Info,
            "Token local do Dock/Stream Deck regenerado. Atualize as URLs no OBS e Stream Deck.",
        )
        .await;
        Ok(next)
    }

    pub async fn dock_state_json(&self) -> Result<String> {
        let persisted = self.persisted.read().await;
        let runtime = self.runtime.read().await;
        let req = current_request(&runtime);
        let payload = serde_json::json!({
            "botConnected": runtime.bot_status.connected,
            "playerStatus": runtime.probe.status,
            "pixggPhase": runtime.pixgg.phase,
            "requestsOpen": persisted.settings.request_limits.requests_open,
            "nowTitle": runtime.probe.title,
            "nowArtist": runtime.probe.artist,
            "nowRequestedBy": req.as_ref().map(|r| &r.requested_by),
            "paidRequests": persisted.paid_requests,
            "needsAttention": persisted.needs_attention,
            "queue": persisted.queue,
        });
        Ok(payload.to_string())
    }

    pub async fn handle_dock_action(
        self: &Arc<Self>,
        action: &str,
        payload: &serde_json::Value,
    ) -> CommandResult {
        match action {
            "play" | "pause" | "togglePlayPause" | "skip" | "previous" => {
                self.player_control(action).await
            }
            "requestsOpen" => {
                self.set_requests_open(true).await;
                CommandResult::ok("Pedidos abertos.")
            }
            "requestsClose" => {
                self.set_requests_open(false).await;
                CommandResult::ok("Pedidos fechados.")
            }
            "approvePaid" => {
                let id = payload["id"].as_str().unwrap_or("");
                match self.approve_paid_request(id).await {
                    Ok(_) => CommandResult::ok("Pedido pago adicionado furando a fila."),
                    Err(e) => CommandResult::error(e.to_string()),
                }
            }
            "dismissPaid" => {
                let id = payload["id"].as_str().unwrap_or("");
                self.dismiss_paid_request(id).await;
                CommandResult::ok("Pedido pago dispensado.")
            }
            "approveAttention" => {
                let id = payload["id"].as_str().unwrap_or("").to_string();
                let track: Option<crate::models::TrackMatch> =
                    serde_json::from_value(payload["track"].clone()).ok();
                if id.is_empty() || track.is_none() {
                    return CommandResult::error("Faixa ou pedido inválido.");
                }
                match self
                    .approve_request(crate::models::ApproveRequestPayload {
                        request_id: Some(id),
                        track,
                    })
                    .await
                {
                    Ok(_) => CommandResult::ok("Versão escolhida e recolocada na fila."),
                    Err(e) => CommandResult::error(e.to_string()),
                }
            }
            "removeQueue" | "removeAttention" => {
                let id = payload["id"].as_str().unwrap_or("");
                self.remove_request(id).await;
                CommandResult::ok("Pedido removido.")
            }
            _ => CommandResult::error("Ação desconhecida no Dock."),
        }
    }

    pub async fn handle_stream_deck_command(self: &Arc<Self>, command: &str) -> CommandResult {
        match command {
            "skip" => self.player_control("skip").await,
            "pause" => self.player_control("togglePlayPause").await,
            "requests/open" => {
                self.set_requests_open(true).await;
                CommandResult::ok("Pedidos abertos.")
            }
            "requests/close" => {
                self.set_requests_open(false).await;
                CommandResult::ok("Pedidos fechados.")
            }
            "requests/toggle" => {
                let open = self
                    .persisted
                    .read()
                    .await
                    .settings
                    .request_limits
                    .requests_open;
                self.set_requests_open(!open).await;
                CommandResult::ok(if !open {
                    "Pedidos abertos."
                } else {
                    "Pedidos fechados."
                })
            }
            _ => CommandResult::error("Comando Stream Deck desconhecido."),
        }
    }
}

/// Validates and normalizes a Twitch login name (`[a-z0-9_]{1,25}`).
pub(crate) fn normalize_twitch_login(raw: &str) -> Option<String> {
    let login = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if login.is_empty()
        || login.len() > 25
        || !login
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return None;
    }
    Some(login)
}

/// Calls Twitch Helix `GET /helix/users?login=<login>` and returns:
/// - `Some(Some(url))` when the user has a valid `https://` `profile_image_url`,
/// - `Some(None)` when Twitch responded 200 with no matching user (cacheable miss),
/// - `None` on network/auth error (do not cache permanently).
async fn fetch_twitch_avatar_from_helix(
    client: &reqwest::Client,
    client_id: &str,
    token: &str,
    login: &str,
) -> Option<Option<String>> {
    let mut url = reqwest::Url::parse("https://api.twitch.tv/helix/users").ok()?;
    url.query_pairs_mut().append_pair("login", login);
    let resp = client
        .get(url)
        .header("Client-Id", client_id)
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let payload: serde_json::Value = resp.json().await.ok()?;
    let avatar = payload
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|arr| arr.first())
        .and_then(|u| u.get("profile_image_url"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|u| u.starts_with("https://"))
        .map(str::to_string);
    Some(avatar)
}

/// The request behind the track playing now. Only credited while it still
/// matches what the player reports, so attribution can't go stale across
/// tracks.
pub(super) fn current_request(runtime: &RuntimeState) -> Option<crate::models::NowPlayingRequest> {
    let probe = &runtime.probe;
    let playing = !probe.title.is_empty()
        && ["playing", "paused", "loading"]
            .iter()
            .any(|state| probe.status.eq_ignore_ascii_case(state));
    runtime.now_playing_request.as_ref().and_then(|item| {
        let matches_track = item
            .track
            .as_ref()
            .map(|track| {
                queue_engine::normalize_text(&track.title)
                    == queue_engine::normalize_text(&probe.title)
            })
            .unwrap_or(false);
        (matches_track && playing).then(|| crate::models::NowPlayingRequest {
            requested_by: item.requested_by.clone(),
            source: item.source.clone(),
            tier: item.tier,
            paid_amount_label: item.paid_amount_label.clone(),
        })
    })
}

/// The track position now: the player's last report, advanced by the time
/// since while it's playing. Reports only arrive every couple of seconds.
fn current_position(probe: &ProbeSnapshot, now: chrono::DateTime<chrono::Utc>) -> Option<i64> {
    let reported = probe.position_ms?;
    let mut position = reported;
    if probe.status.eq_ignore_ascii_case("playing") {
        let since = probe
            .updated_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map(|at| now.signed_duration_since(at).num_milliseconds().max(0))
            .unwrap_or(0);
        position += since;
    }
    Some(match probe.duration_ms {
        Some(duration) => position.min(duration),
        None => position,
    })
}

/// How viewers can ask for a song, in one line (pt-BR).
fn request_hint(settings: &crate::models::AppSettings, points_live: bool) -> String {
    let command = settings.twitch.request_command.trim();
    let cost = settings.channel_points.cost;
    match (points_live, settings.channel_points.points_only) {
        (true, true) => format!("Pedir: {cost} pontos"),
        (true, false) => format!("Pedir: {command} + música ou {cost} pontos"),
        _ => format!("Pedir: {command} + música"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(status: &str, position: i64, updated: &str) -> ProbeSnapshot {
        ProbeSnapshot {
            status: status.to_string(),
            position_ms: Some(position),
            duration_ms: Some(200_000),
            updated_at: Some(updated.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn position_advances_only_while_playing() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-29T12:00:03Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let reported = "2026-09-29T12:00:00Z";
        assert_eq!(current_position(&probe("Playing", 10_000, reported), now), Some(13_000));
        assert_eq!(current_position(&probe("Paused", 10_000, reported), now), Some(10_000));
        // Never past the end of the track.
        assert_eq!(current_position(&probe("Playing", 199_000, reported), now), Some(200_000));
    }

    #[test]
    fn hint_matches_how_requests_are_taken() {
        let mut settings = crate::models::AppSettings::default();
        settings.twitch.request_command = "!sr".into();
        settings.channel_points.cost = 500;
        assert_eq!(request_hint(&settings, false), "Pedir: !sr + música");
        assert_eq!(request_hint(&settings, true), "Pedir: !sr + música ou 500 pontos");
        settings.channel_points.points_only = true;
        assert_eq!(request_hint(&settings, true), "Pedir: 500 pontos");
        // Points-only only applies while the reward is actually live.
        assert_eq!(request_hint(&settings, false), "Pedir: !sr + música");
    }
}
