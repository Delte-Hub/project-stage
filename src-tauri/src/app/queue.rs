//! Request intake and the queue: validation, matching, approval, dispatch.

use super::*;

impl AppContext {
    /// Read-only snapshot of the persisted queue, used by the `!queue` chat
    /// command.
    pub async fn current_queue(&self) -> Vec<QueueItem> {
        self.persisted.read().await.queue.clone()
    }

    pub async fn process_request(
        self: &Arc<Self>,
        requested_by: &str,
        query: &str,
        is_privileged: bool,
        source: &str,
    ) -> CommandResult {
        self.process_request_with_tier(
            requested_by,
            query,
            is_privileged,
            source,
            crate::models::QueueTier::Normal,
            None,
        )
        .await
    }

    pub async fn process_request_with_tier(
        self: &Arc<Self>,
        requested_by: &str,
        query: &str,
        is_privileged: bool,
        source: &str,
        tier: crate::models::QueueTier,
        paid_amount_label: Option<String>,
    ) -> CommandResult {
        self.process_request_with_redemption(
            requested_by,
            query,
            is_privileged,
            source,
            tier,
            paid_amount_label,
            None,
        )
        .await
        .0
    }

    /// Processes a request and returns `(CommandResult, sent_to_needs_attention)`.
    /// When `is_confident` is false (or no match is found), the request is NOT
    /// placed into the active queue — it goes to `needs_attention` with up to 3
    /// suggested options and holds any attached Channel Points redemption.
    pub(super) async fn process_request_with_redemption(
        self: &Arc<Self>,
        requested_by: &str,
        query: &str,
        is_privileged: bool,
        source: &str,
        tier: crate::models::QueueTier,
        paid_amount_label: Option<String>,
        pending_redemption: Option<crate::models::PendingRedemption>,
    ) -> (CommandResult, bool) {
        let query = query.trim();
        let snapshot = self.persisted.read().await.clone();

        if let Err(message) = queue_engine::validate_request_for_tier(
            &snapshot.queue,
            &snapshot.settings,
            requested_by,
            query,
            is_privileged,
            tier,
        ) {
            return (CommandResult::error(message), false);
        }

        let mut track = None;
        let mut suggestions: Vec<crate::models::TrackMatch> = Vec::new();
        let mut match_confidence = None;
        match self
            .apple_catalog
            .resolve_request_with_policy(
                query,
                &snapshot.settings.apple_music,
                snapshot.settings.moderation.block_explicit && !is_privileged,
            )
            .await
        {
            Ok(crate::services::apple_catalog::CatalogSearchOutcome::Confident(found_track)) => {
                if let Err(message) = queue_engine::ensure_track_allowed(
                    &snapshot.queue,
                    &snapshot.settings,
                    &found_track,
                    is_privileged,
                ) {
                    return (CommandResult::error(message), false);
                }
                match_confidence = Some(queue_engine::estimate_match_confidence(
                    query,
                    &found_track.title,
                    &found_track.artist_name,
                ));
                track = Some(found_track);
            }
            Ok(crate::services::apple_catalog::CatalogSearchOutcome::Uncertain(options)) => {
                suggestions = options;
                self.add_log(
                    LogLevel::Info,
                    format!(
                        "Busca incerta para \"{query}\" ({} opções). Enviando para Precisa de atenção.",
                        suggestions.len()
                    ),
                )
                .await;
            }
            Ok(crate::services::apple_catalog::CatalogSearchOutcome::NotFound) => {
                self.add_log(
                    LogLevel::Info,
                    format!(
                        "Nenhuma faixa encontrada no Apple Music para \"{query}\". Enviando para Precisa de atenção."
                    ),
                )
                .await;
            }
            Err(error) => {
                self.add_log(
                    LogLevel::Warn,
                    format!("Falha ao buscar \"{query}\" no Apple Music: {error}"),
                )
                .await;
                self.nudge_apple_health();
            }
        }

        let request = queue_engine::build_queue_item_with_tier(
            requested_by,
            query,
            source,
            tier,
            paid_amount_label.clone(),
            track.clone(),
            match_confidence,
        );
        let inserted_position;
        {
            let mut persisted = self.persisted.write().await;
            let live_check = queue_engine::validate_request_for_tier(
                &persisted.queue,
                &persisted.settings,
                requested_by,
                query,
                is_privileged,
                tier,
            )
            .and_then(|()| match track.as_ref() {
                Some(found) => queue_engine::ensure_track_allowed(
                    &persisted.queue,
                    &persisted.settings,
                    found,
                    is_privileged,
                ),
                None => Ok(()),
            });
            if let Err(message) = live_check {
                return (CommandResult::error(message), false);
            }
            if track.is_some() {
                inserted_position =
                    queue_engine::insert_with_priority(&mut persisted.queue, request.clone()) + 1;
            } else {
                let mut attention_item = request.clone();
                attention_item.resolution = ResolutionStatus::ManualReview;
                attention_item.requires_manual_review = true;
                attention_item.handoff_state = QueueHandoffState::ManualReview;
                attention_item.suggestions = suggestions.clone();
                attention_item.pending_redemption = pending_redemption;
                attention_item.handoff_note = Some(if suggestions.is_empty() {
                    "Nenhuma correspondência automática no Apple Music. Escolha a versão certa ou remova."
                        .to_string()
                } else {
                    "Busca sem certeza — escolha uma das opções abaixo com 1 clique ou remova."
                        .to_string()
                });
                attention_item.handoff_updated_at = Some(crate::models::now_iso());
                persisted.needs_attention.push(attention_item);
                inserted_position = 0;
            }
        }

        let _ = self.save_persisted().await;
        self.emit_state().await;

        if let Some(track) = track {
            self.record_accepted_request(&request, &track).await;
            self.add_log(
                LogLevel::Info,
                format!(
                    "Adicionada na fila (#{inserted_position}, {}): \"{}\" — {} (pedido por {}).",
                    tier.label_pt(),
                    track.title,
                    track.artist_name,
                    requested_by
                ),
            )
            .await;
            self.ensure_queue_progress("new matched request").await;
            let tier_suffix = if tier > crate::models::QueueTier::Normal {
                format!(" [{}]", tier.label_pt())
            } else {
                String::new()
            };
            (
                CommandResult::ok(format!(
                    "Na fila (#{inserted_position}{tier_suffix}): {} — {}.",
                    track.title, track.artist_name
                )),
                false,
            )
        } else {
            self.add_log(
                LogLevel::Warn,
                format!(
                    "Pedido \"{query}\" de @{requested_by} movido para Precisa de atenção ({} opções).",
                    suggestions.len()
                ),
            )
            .await;
            (
                CommandResult::ok(format!(
                    "@{requested_by}, não achei certinho. Manda o link ou o nome do cantor junto."
                )),
                true,
            )
        }
    }

    /// Resolves a candidate track for an incoming PixGG/Bits paid request before
    /// placing it into the streamer's "Pedidos pagos" approval list.
    pub(super) async fn resolve_candidate_for_paid(
        &self,
        query: &str,
        settings: &crate::models::AppSettings,
    ) -> (Option<crate::models::TrackMatch>, Option<String>) {
        let track = self
            .apple_catalog
            .search_top_track_with_policy(
                query,
                &settings.apple_music,
                settings.moderation.block_explicit,
            )
            .await
            .ok()
            .flatten();

        let blocked_reason = track
            .as_ref()
            .and_then(|t| queue_engine::check_moderation(settings, t).err());

        (track, blocked_reason)
    }

    /// Enqueues a paid request explicitly approved by the streamer ("Adicionar").
    /// Cuts the line with `PixGg > Bits > SubVip > Normal`.
    pub(super) async fn enqueue_approved_paid_request(
        self: &Arc<Self>,
        requested_by: &str,
        query: &str,
        pre_resolved: Option<crate::models::TrackMatch>,
        source: &str,
        tier: crate::models::QueueTier,
        paid_amount_label: Option<String>,
    ) -> CommandResult {
        let settings = self.current_settings().await;
        let track = if pre_resolved.is_some() {
            pre_resolved
        } else {
            self.apple_catalog
                .search_top_track_with_policy(
                    query,
                    &settings.apple_music,
                    settings.moderation.block_explicit,
                )
                .await
                .ok()
                .flatten()
        };

        let confidence = track.as_ref().map(|t| {
            queue_engine::estimate_match_confidence(query, &t.title, &t.artist_name)
        });
        let request = queue_engine::build_queue_item_with_tier(
            requested_by,
            query,
            source,
            tier,
            paid_amount_label,
            track.clone(),
            confidence,
        );

        let inserted_position = {
            let mut persisted = self.persisted.write().await;
            if track.is_some() {
                queue_engine::insert_with_priority(&mut persisted.queue, request.clone()) + 1
            } else {
                let mut attention_item = request.clone();
                attention_item.resolution = ResolutionStatus::ManualReview;
                attention_item.requires_manual_review = true;
                attention_item.handoff_state = QueueHandoffState::ManualReview;
                attention_item.handoff_note = Some(
                    "Pedido pago sem correspondência automática. Escolha a versão certa para recolocar na fila."
                        .to_string(),
                );
                attention_item.handoff_updated_at = Some(crate::models::now_iso());
                persisted.needs_attention.push(attention_item);
                0
            }
        };

        let _ = self.save_persisted().await;
        self.emit_state().await;

        if let Some(track) = track {
            self.record_accepted_request(&request, &track).await;
            self.ensure_queue_progress("approved paid request").await;
            CommandResult::ok(format!(
                "Fura-fila (#{inserted_position}, {}): {} — {}.",
                tier.label_pt(),
                track.title,
                track.artist_name
            ))
        } else {
            self.send_chat(format!(
                "@{requested_by} não encontrei \"{query}\" automaticamente. Movi para \"Precisa de atenção\" para o streamer escolher a versão certa."
            ))
            .await;
            CommandResult::ok(format!(
                "Pedido pago \"{query}\" movido para Precisa de atenção para escolha da versão certa."
            ))
        }
    }

    pub async fn set_requests_open(&self, open: bool) -> AppState {
        {
            let mut persisted = self.persisted.write().await;
            persisted.settings.request_limits.requests_open = open;
        }
        let _ = self.save_persisted().await;
        self.add_log(
            LogLevel::Info,
            if open {
                "Pedidos de música abertos.".to_string()
            } else {
                "Pedidos de música fechados.".to_string()
            },
        )
        .await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn block_track(
        self: &Arc<Self>,
        id: Option<String>,
        title: String,
        artist: String,
    ) -> AppState {
        let title_trimmed = title.trim().to_string();
        let artist_trimmed = artist.trim().to_string();
        if title_trimmed.is_empty() && id.as_deref().unwrap_or("").trim().is_empty() {
            return self.snapshot().await;
        }
        let removed_items = {
            let mut persisted = self.persisted.write().await;
            let exists = persisted.settings.moderation.blocked_tracks.iter().any(|b| {
                (id.is_some() && b.id == id)
                    || (queue_engine::normalize_text(&b.title)
                        == queue_engine::normalize_text(&title_trimmed)
                        && queue_engine::normalize_text(&b.artist)
                            == queue_engine::normalize_text(&artist_trimmed))
            });
            if !exists {
                persisted.settings.moderation.blocked_tracks.push(
                    crate::models::BlockedTrack {
                        id: id.clone(),
                        title: title_trimmed.clone(),
                        artist: artist_trimmed.clone(),
                    },
                );
            }
            // Remove matching items waiting in queue.
            let mut removed = Vec::new();
            let settings_clone = persisted.settings.clone();
            persisted.queue.retain(|item| {
                let keep = item
                    .track
                    .as_ref()
                    .map(|t| queue_engine::check_moderation(&settings_clone, t).is_ok())
                    .unwrap_or(true);
                if !keep {
                    removed.push(item.clone());
                }
                keep
            });
            removed
        };
        for item in &removed_items {
            self.withdraw_from_player(item).await;
        }
        let _ = self.save_persisted().await;
        self.add_log(
            LogLevel::Info,
            format!("Música bloqueada: \"{title_trimmed}\" — {artist_trimmed}."),
        )
        .await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn unblock_track(&self, index: usize) -> AppState {
        let mut persisted = self.persisted.write().await;
        if index < persisted.settings.moderation.blocked_tracks.len() {
            persisted.settings.moderation.blocked_tracks.remove(index);
        }
        drop(persisted);
        let _ = self.save_persisted().await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn block_artist(self: &Arc<Self>, artist: String) -> AppState {
        let trimmed = artist.trim().to_string();
        if trimmed.is_empty() {
            return self.snapshot().await;
        }
        let removed_items = {
            let mut persisted = self.persisted.write().await;
            let norm = queue_engine::normalize_text(&trimmed);
            if !persisted
                .settings
                .moderation
                .blocked_artists
                .iter()
                .any(|a| queue_engine::normalize_text(a) == norm)
            {
                persisted.settings.moderation.blocked_artists.push(trimmed.clone());
            }
            let mut removed = Vec::new();
            let settings_clone = persisted.settings.clone();
            persisted.queue.retain(|item| {
                let keep = item
                    .track
                    .as_ref()
                    .map(|t| queue_engine::check_moderation(&settings_clone, t).is_ok())
                    .unwrap_or(true);
                if !keep {
                    removed.push(item.clone());
                }
                keep
            });
            removed
        };
        for item in &removed_items {
            self.withdraw_from_player(item).await;
        }
        let _ = self.save_persisted().await;
        self.add_log(LogLevel::Info, format!("Artista bloqueado: {trimmed}."))
            .await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn unblock_artist(&self, artist: String) -> AppState {
        let norm = queue_engine::normalize_text(&artist);
        {
            let mut persisted = self.persisted.write().await;
            persisted
                .settings
                .moderation
                .blocked_artists
                .retain(|a| queue_engine::normalize_text(a) != norm);
        }
        let _ = self.save_persisted().await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn enqueue_manual_request(
        self: &Arc<Self>,
        requested_by: &str,
        query: &str,
    ) -> CommandResult {
        self.process_request(requested_by, query, true, "dashboard")
            .await
    }

    /// Drops a request whose song has started playing. Unlike
    /// `remove_request`, it never touches the player: the song is meant to
    /// play.
    pub(super) async fn retire_playing_request(self: &Arc<Self>, id: &str) {
        {
            let mut persisted = self.persisted.write().await;
            persisted.queue.retain(|item| item.id != id);
        }
        let _ = self.save_persisted().await;
        self.emit_state().await;
    }

    pub async fn remove_request(self: &Arc<Self>, id: &str) -> AppState {
        let (removed_from_queue, removed_from_attention) = {
            let mut persisted = self.persisted.write().await;
            let removed_from_queue = persisted.queue.iter().find(|item| item.id == id).cloned();
            let removed_from_attention = persisted
                .needs_attention
                .iter()
                .find(|item| item.id == id)
                .cloned();
            persisted.queue.retain(|item| item.id != id);
            persisted.needs_attention.retain(|item| item.id != id);
            (removed_from_queue, removed_from_attention)
        };
        if let Some(item) = removed_from_queue {
            self.withdraw_from_player(&item).await;
            if let Some(pending) = item.pending_redemption.as_ref() {
                self.settle_pending_redemption(pending, false).await;
            }
        }
        if let Some(item) = removed_from_attention {
            if let Some(pending) = item.pending_redemption.as_ref() {
                self.settle_pending_redemption(pending, false).await;
            }
        }
        let _ = self.save_persisted().await;
        self.emit_state().await;
        self.ensure_queue_progress("queue removal").await;
        self.snapshot().await
    }

    pub async fn clear_queue(&self) -> AppState {
        let removed = {
            let mut persisted = self.persisted.write().await;
            std::mem::take(&mut persisted.queue)
        };
        for item in &removed {
            self.withdraw_from_player(item).await;
        }
        let _ = self.save_persisted().await;
        self.emit_state().await;
        self.snapshot().await
    }

    pub async fn remove_latest_request_by_user(
        self: &Arc<Self>,
        requested_by: &str,
    ) -> CommandResult {
        let removed = {
            let mut persisted = self.persisted.write().await;
            queue_engine::remove_latest_request_by_user(&mut persisted.queue, requested_by).or_else(
                || {
                    queue_engine::remove_latest_request_by_user(
                        &mut persisted.needs_attention,
                        requested_by,
                    )
                },
            )
        };

        match removed {
            Some(item) => {
                self.withdraw_from_player(&item).await;
                if let Some(pending) = item.pending_redemption.as_ref() {
                    self.settle_pending_redemption(pending, false).await;
                }
                let _ = self.save_persisted().await;
                self.emit_state().await;
                self.add_log(
                    LogLevel::Info,
                    format!("Removido último pedido de {requested_by}."),
                )
                .await;
                self.ensure_queue_progress("user remove").await;
                CommandResult::ok("Removi o seu pedido mais recente da fila.")
            }
            // Nothing waiting, but their own request may be the one playing.
            None if self.is_playing_request_of(requested_by).await => {
                match self.player_bridge.run_command(&self.handle, "skip", None).await {
                    Ok(_) => {
                        self.runtime.write().await.now_playing_request = None;
                        self.add_log(
                            LogLevel::Info,
                            format!("Pulada música em reprodução de {requested_by} (!remove)."),
                        )
                        .await;
                        CommandResult::ok("Pulei a sua música que estava tocando.")
                    }
                    Err(error) => {
                        CommandResult::error(format!("Não consegui pular sua música: {error}"))
                    }
                }
            }
            None => CommandResult::error("Você não tem nenhum pedido ativo na fila para remover."),
        }
    }

    /// Whether the track playing now is this viewer's request.
    async fn is_playing_request_of(&self, requested_by: &str) -> bool {
        let runtime = self.runtime.read().await;
        overlay::current_request(&runtime)
            .is_some_and(|request| request.requested_by.eq_ignore_ascii_case(requested_by))
    }

    /// A request removed after it was handed to the player also has to leave
    /// the player's own queue, or the song still plays.
    async fn withdraw_from_player(&self, item: &QueueItem) {
        if item.handoff_state != QueueHandoffState::SentToPlayer {
            return;
        }
        let Some(track) = item.track.as_ref() else {
            return;
        };
        let outcome = self.player_bridge.withdraw_track(&self.handle, &track.id).await;
        let note = match outcome {
            queue_engine::UnqueueOutcome::Removed => "taken out of Apple Music's Playing Next",
            queue_engine::UnqueueOutcome::Absent => "it was no longer in Apple Music's queue",
            queue_engine::UnqueueOutcome::Playing => "it was already playing, so it was skipped",
            queue_engine::UnqueueOutcome::Unsupported => "it will be skipped when it starts",
        };
        self.add_log(
            LogLevel::Info,
            format!("Withdrew \"{}\" from the player: {note}.", track.title),
        )
        .await;
    }

    pub async fn search_apple_music(&self, query: &str) -> Result<SearchResult> {
        let settings = self.current_settings().await;
        let matches = self
            .apple_catalog
            .search_tracks(query, &settings.apple_music)
            .await?;
        Ok(SearchResult {
            query: query.to_string(),
            matches,
        })
    }

    pub async fn open_track(&self, payload: OpenTrackPayload) -> CommandResult {
        match self.resolve_track_target(payload).await {
            Ok(target) => match window_shell::open_external(&target) {
                Ok(_) => {
                    self.add_log(
                        LogLevel::Info,
                        format!("Opened Apple Music target: {target}"),
                    )
                    .await;
                    CommandResult::ok("Opened the request in Apple Music.")
                }
                Err(error) => {
                    self.add_log(
                        LogLevel::Error,
                        format!("Open track failed for target {target}: {error}"),
                    )
                    .await;
                    CommandResult::error(error.to_string())
                }
            },
            Err(error) => {
                self.add_log(
                    LogLevel::Error,
                    format!("Open track target resolution failed: {error}"),
                )
                .await;
                CommandResult::error(error.to_string())
            }
        }
    }

    pub(super) async fn update_request_handoff(
        &self,
        request_id: &str,
        state: QueueHandoffState,
        note: Option<String>,
    ) {
        let mut changed = false;
        {
            let mut persisted = self.persisted.write().await;
            if let Some(item) = persisted
                .queue
                .iter_mut()
                .find(|item| item.id == request_id)
            {
                item.handoff_state = state;
                item.handoff_note = note.filter(|value| !value.trim().is_empty());
                item.handoff_updated_at = Some(crate::models::now_iso());
                if matches!(item.handoff_state, QueueHandoffState::SentToPlayer) {
                    item.dispatched_at = item.handoff_updated_at.clone();
                }
                changed = true;
            }
        }

        if changed {
            let _ = self.save_persisted().await;
            self.emit_state().await;
        }
    }

    pub(super) async fn ensure_queue_progress(self: &Arc<Self>, reason: &str) {
        {
            let mut runtime = self.runtime.write().await;
            // While Listen together plays another streamer's music, requests
            // wait in the queue; the next followed song would replace them.
            if runtime.auto_handoff_in_flight || runtime.listen.phase != "off" {
                return;
            }
            runtime.auto_handoff_in_flight = true;
        }

        let ctx = Arc::clone(self);
        let outcome = advance_queue_with(&self.persisted, |track_id| {
            let ctx = Arc::clone(&ctx);
            let id = track_id.to_string();
            async move {
                ctx.player_bridge
                    .dispatch_track(&ctx.handle, &id)
                    .await
                    .map_err(|error| error.to_string())
            }
        })
        .await;

        {
            let mut runtime = self.runtime.write().await;
            runtime.auto_handoff_in_flight = false;
        }

        for sidelined in &outcome.sidelined {
            let notice = format_attention_chat_notice(&sidelined.item);
            self.send_chat(notice).await;
            self.add_log(
                LogLevel::Warn,
                format!(
                    "Pedido de @{} movido para Precisa de atenção ({}): {}",
                    sidelined.item.requested_by, reason, sidelined.reason
                ),
            )
            .await;
            if sidelined.explicit_restricted {
                self.raise_alert(crate::models::Alert {
                    id: "apple-content-restriction".to_string(),
                    tone: crate::models::AlertTone::Warn,
                    title: "Apple Music recusou faixa por restrição de conteúdo".to_string(),
                    detail: sidelined.reason.clone(),
                    action: None,
                })
                .await;
            }
        }

        if let Some((title, detail)) = &outcome.dispatched {
            self.add_log(
                LogLevel::Info,
                format!("Auto-fila enviou \"{title}\" ({reason}): {detail}"),
            )
            .await;
        } else if let Some((title, detail)) = &outcome.player_unavailable {
            self.add_log(
                LogLevel::Warn,
                format!("Auto-fila aguardando player para \"{title}\" ({reason}): {detail}"),
            )
            .await;
        }

        if outcome.changed {
            let _ = self.save_persisted().await;
            self.emit_state().await;
        }
    }

    pub async fn dispatch_next_request(self: &Arc<Self>) -> Result<AppState> {
        self.dispatch_request_inner("dashboard dispatch").await?;
        Ok(self.snapshot().await)
    }

    pub(super) async fn dispatch_request_inner(self: &Arc<Self>, source: &str) -> Result<()> {
        let request = {
            let persisted = self.persisted.read().await;
            let Some(request) = persisted.queue.first().cloned() else {
                anyhow::bail!("Nenhum pedido pronto na fila.");
            };

            if request.track.is_none() || request.requires_manual_review {
                anyhow::bail!("O pedido atual precisa de revisão em Precisa de atenção.");
            }

            if !matches!(
                request.handoff_state,
                QueueHandoffState::PendingMatch
                    | QueueHandoffState::ReadyToSend
                    | QueueHandoffState::FailedDispatch
            ) {
                anyhow::bail!("O pedido atual não pode ser enviado agora.");
            }

            request
        };

        let track = request.track.as_ref().expect("dispatch requires a track");
        let outcome = self.player_bridge.dispatch_track(&self.handle, &track.id).await;

        let (ok, detail) = match &outcome {
            Ok(summary) => (true, summary.clone()),
            Err(error) => (false, error.to_string()),
        };

        if !ok && !is_player_unavailable_error(&detail) {
            let is_content_restricted = is_content_restriction_error(&detail, track.explicit);
            let clear_note = if is_content_restricted {
                format!(
                    "O Apple Music recusou tocar \"{}\" — {} por restrição de conteúdo na sua conta (faixa explícita/classificação etária). Escolha outra versão ou remova.",
                    track.title, track.artist_name
                )
            } else {
                format!(
                    "Não foi possível tocar \"{}\" — {} no Apple Music ({detail}). Escolha outra versão ou remova.",
                    track.title, track.artist_name
                )
            };

            let sidelined = {
                let mut persisted = self.persisted.write().await;
                let PersistedState {
                    queue,
                    needs_attention,
                    ..
                } = &mut *persisted;
                sideline_item_to_attention(
                    queue,
                    needs_attention,
                    &request.id,
                    clear_note.clone(),
                    is_content_restricted,
                )
            };
            let _ = self.save_persisted().await;
            self.add_log(LogLevel::Warn, clear_note.clone()).await;
            if let Some(item) = sidelined {
                self.send_chat(format_attention_chat_notice(&item)).await;
            }
            if is_content_restricted {
                self.raise_alert(crate::models::Alert {
                    id: "apple-content-restriction".to_string(),
                    tone: crate::models::AlertTone::Warn,
                    title: "Apple Music recusou faixa por restrição de conteúdo".to_string(),
                    detail: clear_note.clone(),
                    action: None,
                })
                .await;
            }
            self.emit_state().await;
            self.ensure_queue_progress("failed manual dispatch").await;
            anyhow::bail!(clear_note);
        }

        self.add_log(
            if ok { LogLevel::Info } else { LogLevel::Warn },
            format!(
                "Envio para o player de \"{}\" via {}: {}",
                track.title, source, detail
            ),
        )
        .await;

        let handoff_note = if ok {
            Some(format!("Enviado via {source}: {detail}"))
        } else {
            Some(detail.clone())
        };
        self.update_request_handoff(
            &request.id,
            if ok {
                QueueHandoffState::SentToPlayer
            } else {
                QueueHandoffState::FailedDispatch
            },
            handoff_note,
        )
        .await;

        if ok {
            Ok(())
        } else {
            anyhow::bail!(detail)
        }
    }

    pub async fn approve_request(
        self: &Arc<Self>,
        payload: ApproveRequestPayload,
    ) -> Result<AppState> {
        let target_id = if let Some(request_id) = payload.request_id.clone() {
            request_id
        } else {
            let persisted = self.persisted.read().await;
            persisted
                .needs_attention
                .first()
                .or_else(|| persisted.queue.first())
                .map(|item| item.id.clone())
                .ok_or_else(|| anyhow!("Nenhum pedido disponível para aprovar."))?
        };

        let (restored, pending_redemption) = {
            let mut persisted = self.persisted.write().await;
            let PersistedState {
                queue,
                needs_attention,
                ..
            } = &mut *persisted;
            let mut restored =
                restore_item_from_attention(queue, needs_attention, &target_id, payload.track.clone())?;
            let pending = restored.pending_redemption.take();
            (restored, pending)
        };

        if let Some(pending) = pending_redemption.as_ref() {
            self.settle_pending_redemption(pending, true).await;
        }

        if let Some(track) = restored.track.as_ref() {
            self.record_accepted_request(&restored, track).await;
            self.add_log(
                LogLevel::Info,
                format!(
                    "Versão corrigida para @{}: \"{}\" — {} voltou para a fila.",
                    restored.requested_by, track.title, track.artist_name
                ),
            )
            .await;
        }

        self.save_persisted().await?;
        self.emit_state().await;
        self.ensure_queue_progress("request approved").await;
        Ok(self.snapshot().await)
    }

    pub async fn send_request_to_manual_review(self: &Arc<Self>, id: &str) -> Result<AppState> {
        let sidelined = {
            let mut persisted = self.persisted.write().await;
            let PersistedState {
                queue,
                needs_attention,
                ..
            } = &mut *persisted;
            sideline_item_to_attention(
                queue,
                needs_attention,
                id,
                "Movido manualmente para Precisa de atenção.".to_string(),
                false,
            )
            .ok_or_else(|| anyhow!("O pedido selecionado não existe mais na fila."))?
        };

        self.withdraw_from_player(&sidelined).await;
        self.send_chat(format_attention_chat_notice(&sidelined)).await;
        self.save_persisted().await?;
        self.emit_state().await;
        self.ensure_queue_progress("moved to needs attention").await;
        Ok(self.snapshot().await)
    }

    pub(super) async fn resolve_track_target(&self, payload: OpenTrackPayload) -> Result<String> {
        if let Some(url) = payload.url.filter(|value| !value.trim().is_empty()) {
            return Ok(url);
        }

        if let Some(request) = self.find_request(payload.request_id.as_deref()).await {
            if let Some(track) = request.track {
                return Ok(track.url);
            }

            let settings = self.current_settings().await;
            return Ok(AppleCatalog::build_search_url(
                &request.query,
                &settings.apple_music.storefront,
            ));
        }

        if let Some(query) = payload.query.filter(|value| !value.trim().is_empty()) {
            let settings = self.current_settings().await;
            return Ok(AppleCatalog::build_search_url(
                &query,
                &settings.apple_music.storefront,
            ));
        }

        Err(anyhow!("No Apple Music target was available to open."))
    }

    pub async fn find_request(&self, request_id: Option<&str>) -> Option<QueueItem> {
        let persisted = self.persisted.read().await;
        match request_id {
            Some(id) => persisted
                .queue
                .iter()
                .find(|item| item.id == id)
                .or_else(|| persisted.needs_attention.iter().find(|item| item.id == id))
                .cloned(),
            None => persisted.queue.first().cloned(),
        }
    }

    /// Records every accepted request in HistoryStore and asynchronously adds
    /// the song to the configured Apple Music library playlist.
    pub(super) async fn record_accepted_request(
        self: &Arc<Self>,
        request: &QueueItem,
        track: &crate::models::TrackMatch,
    ) {
        let entry = crate::models::HistoryEntry {
            id: request.id.clone(),
            timestamp: request.submitted_at.clone(),
            requested_by: request.requested_by.clone(),
            track_id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist_name.clone(),
            album: track.album_name.clone(),
            artwork_url: track.artwork_url.clone(),
            origin: Some(crate::models::RequestOrigin::from_source(&request.source)),
            paid_amount_label: request.paid_amount_label.clone(),
        };
        if let Err(error) = self.history.lock().await.append(entry) {
            self.add_log(
                LogLevel::Warn,
                format!("Não consegui gravar o pedido no histórico: {error}"),
            )
            .await;
        }

        let settings = self.current_settings().await;
        if settings.apple_music.save_to_playlist && !track.id.trim().is_empty() {
            let playlist_name = settings.apple_music.playlist_name.trim().to_string();
            let song_id = track.id.clone();
            let title = track.title.clone();
            let context = Arc::clone(self);
            tauri::async_runtime::spawn(async move {
                let payload = serde_json::json!({
                    "songId": song_id,
                    "playlistName": playlist_name,
                })
                .to_string();
                match context
                    .player_bridge
                    .run_command(&context.handle, "saveToPlaylist", Some(&payload))
                    .await
                {
                    Ok(detail) => {
                        context
                            .add_log(LogLevel::Info, format!("Playlist Apple Music ({title}): {detail}"))
                            .await;
                    }
                    Err(error) => {
                        context
                            .add_log(
                                LogLevel::Warn,
                                format!("Não consegui salvar \"{title}\" na playlist do Apple Music: {error}"),
                            )
                            .await;
                    }
                }
            });
        }
    }

    pub async fn get_history(
        &self,
        search: &str,
        origin: Option<crate::models::RequestOrigin>,
        limit: usize,
    ) -> Vec<crate::models::HistoryEntry> {
        self.history.lock().await.query_history(search, origin, limit)
    }

    pub async fn get_ranking(
        &self,
        year: Option<i32>,
        month: Option<u32>,
        limit: usize,
    ) -> Vec<crate::models::RankingRow> {
        self.history.lock().await.ranking(year, month, limit)
    }

    pub async fn get_retrospective(
        &self,
        kind: &str,
        year: i32,
        month: Option<u32>,
    ) -> crate::models::RetrospectiveReport {
        let mut report = self.history.lock().await.retrospective(kind, year, month);
        let apple_settings = self.current_settings().await.apple_music;

        // 1) Pull Twitch profile avatars for "Quem mais pediu" (cached via Helix /users).
        for requester in &mut report.top_requesters {
            if requester.artwork_url.is_none() {
                requester.artwork_url = self.resolve_twitch_avatar(&requester.label).await;
            }
        }

        // 2) Fill in missing album covers for Top 5 tracks from Apple Music catalog.
        for track in &mut report.top_tracks {
            if track.artwork_url.is_none() {
                let q = if track.secondary.trim().is_empty() {
                    track.label.clone()
                } else {
                    format!("{} - {}", track.label, track.secondary)
                };
                if let Ok(Some(found)) = self.apple_catalog.search_top_track(&q, &apple_settings).await {
                    track.artwork_url = found.artwork_url;
                }
            }
        }

        // 3) Fill in missing artist images for Top Artistas from Apple Music catalog.
        for artist in &mut report.top_artists {
            if artist.artwork_url.is_none() {
                if let Ok(Some(found)) = self
                    .apple_catalog
                    .search_top_track(&artist.label, &apple_settings)
                    .await
                {
                    artist.artwork_url = found.artwork_url;
                }
            }
        }

        report
    }
}

pub(crate) fn is_content_restriction_error(detail: &str, track_is_explicit: bool) -> bool {
    let lower = detail.to_lowercase();
    lower.contains("content_restricted")
        || lower.contains("explicit")
        || lower.contains("parental")
        || lower.contains("age restrict")
        || lower.contains("content restrict")
        || (track_is_explicit && lower.contains("not authorized to play"))
}

/// Errors caused by the player window/session itself not being ready yet
/// (rather than the requested track being invalid/unplayable). When these occur,
/// we keep the track waiting in the queue instead of dumping the whole queue.
pub(crate) fn is_player_unavailable_error(detail: &str) -> bool {
    let lower = detail.to_lowercase();
    lower.contains("musickit is not ready")
        || lower.contains("not signed in to apple music")
        || lower.contains("player window")
        || lower.contains("not open")
        || lower.contains("disconnected")
}

pub(crate) fn format_attention_chat_notice(item: &QueueItem) -> String {
    let label = item
        .track
        .as_ref()
        .map(|t| format!("{} — {}", t.title, t.artist_name))
        .unwrap_or_else(|| item.query.clone());
    if item.explicit_restricted {
        format!(
            "@{} não consegui tocar \"{label}\" por restrição de conteúdo na conta Apple Music. Movi para \"Precisa de atenção\" para o streamer escolher outra versão e segui para a próxima da fila.",
            item.requested_by
        )
    } else {
        format!(
            "@{} não consegui tocar \"{label}\". Movi para \"Precisa de atenção\" para o streamer escolher outra versão ou remover, e segui para a próxima da fila.",
            item.requested_by
        )
    }
}

pub(crate) fn sideline_item_to_attention(
    queue: &mut Vec<QueueItem>,
    needs_attention: &mut Vec<QueueItem>,
    id: &str,
    note: String,
    explicit_restricted: bool,
) -> Option<QueueItem> {
    let pos = queue.iter().position(|item| item.id == id)?;
    let mut item = queue.remove(pos);
    item.resolution = ResolutionStatus::ManualReview;
    item.requires_manual_review = true;
    item.explicit_restricted = explicit_restricted;
    item.handoff_state = QueueHandoffState::ManualReview;
    item.handoff_note = Some(note);
    item.handoff_updated_at = Some(crate::models::now_iso());
    needs_attention.retain(|existing| existing.id != item.id);
    needs_attention.push(item.clone());
    Some(item)
}

pub(crate) fn restore_item_from_attention(
    queue: &mut Vec<QueueItem>,
    needs_attention: &mut Vec<QueueItem>,
    target_id: &str,
    track: Option<crate::models::TrackMatch>,
) -> Result<QueueItem> {
    let mut item = if let Some(pos) = needs_attention.iter().position(|i| i.id == target_id) {
        needs_attention.remove(pos)
    } else if let Some(pos) = queue.iter().position(|i| i.id == target_id) {
        queue.remove(pos)
    } else {
        anyhow::bail!("O pedido selecionado não existe mais.");
    };

    if let Some(chosen) = track {
        item.track = Some(chosen.clone());
        item.resolution = ResolutionStatus::Matched;
        item.resolved_track_url = Some(chosen.url.clone());
        item.match_confidence = Some(queue_engine::estimate_match_confidence(
            &item.query,
            &chosen.title,
            &chosen.artist_name,
        ));
    }

    if item.track.is_none() {
        anyhow::bail!("Escolha uma faixa do Apple Music para recolocar na fila.");
    }

    item.requires_manual_review = false;
    item.explicit_restricted = false;
    item.suggestions.clear();
    item.handoff_state = QueueHandoffState::ReadyToSend;
    item.handoff_note = Some("Versão corrigida e recolocada na fila.".to_string());
    item.handoff_updated_at = Some(crate::models::now_iso());

    let mut queued_copy = item.clone();
    queued_copy.pending_redemption = None;
    queue_engine::insert_with_priority(queue, queued_copy);
    Ok(item)
}

#[derive(Debug, Clone)]
pub(crate) struct SidelinedNotice {
    pub item: QueueItem,
    pub reason: String,
    pub explicit_restricted: bool,
}

#[derive(Debug, Default)]
pub(crate) struct QueueAdvanceOutcome {
    pub changed: bool,
    pub sidelined: Vec<SidelinedNotice>,
    pub dispatched: Option<(String, String)>,
    pub player_unavailable: Option<(String, String)>,
}

/// Advances the active queue without ever letting an invalid or failing song
/// block the songs behind it. Any front item that lacks a valid track, needs
/// manual review, or fails playback dispatch is removed from `queue`, moved to
/// `needs_attention`, recorded for chat notification, and the loop immediately
/// continues to the next playable song in `queue`.
pub(crate) async fn advance_queue_with<F, Fut>(
    persisted_lock: &tokio::sync::RwLock<PersistedState>,
    mut dispatch_fn: F,
) -> QueueAdvanceOutcome
where
    F: FnMut(&str) -> Fut,
    Fut: std::future::Future<Output = std::result::Result<String, String>>,
{
    let mut outcome = QueueAdvanceOutcome::default();

    loop {
        let candidate = {
            let mut persisted = persisted_lock.write().await;

            // 1. Drain any invalid/unmatched/manual-review items sitting at the front.
            while let Some(front) = persisted.queue.first() {
                let invalid_front = front.track.is_none()
                    || front.requires_manual_review
                    || front.resolution == ResolutionStatus::ManualReview
                    || front.handoff_state == QueueHandoffState::ManualReview
                    || front.track.as_ref().is_some_and(|t| t.id.trim().is_empty());

                if !invalid_front {
                    break;
                }

                let id = front.id.clone();
                let reason = front.handoff_note.clone().unwrap_or_else(|| {
                    "Faixa inválida ou sem correspondência automática. Escolha a versão certa ou remova."
                        .to_string()
                });
                let explicit_restricted = front.explicit_restricted;
                let PersistedState {
                    queue,
                    needs_attention,
                    ..
                } = &mut *persisted;
                if let Some(moved) = sideline_item_to_attention(
                    queue,
                    needs_attention,
                    &id,
                    reason.clone(),
                    explicit_restricted,
                ) {
                    outcome.changed = true;
                    outcome.sidelined.push(SidelinedNotice {
                        item: moved,
                        reason,
                        explicit_restricted,
                    });
                } else {
                    break;
                }
            }

            if !persisted.settings.player.auto_queue {
                return outcome;
            }

            let Some(front) = persisted.queue.first().cloned() else {
                return outcome;
            };

            if !matches!(
                front.handoff_state,
                QueueHandoffState::PendingMatch
                    | QueueHandoffState::ReadyToSend
                    | QueueHandoffState::FailedDispatch
            ) {
                return outcome;
            }

            front
        };

        let Some(track) = candidate.track.clone() else {
            continue;
        };

        match dispatch_fn(&track.id).await {
            Ok(summary) => {
                let mut persisted = persisted_lock.write().await;
                if let Some(item) = persisted.queue.iter_mut().find(|i| i.id == candidate.id) {
                    let now = crate::models::now_iso();
                    item.handoff_state = QueueHandoffState::SentToPlayer;
                    item.handoff_note = Some(summary.clone());
                    item.handoff_updated_at = Some(now.clone());
                    item.dispatched_at = Some(now);
                    outcome.changed = true;
                }
                outcome.dispatched = Some((track.title, summary));
                return outcome;
            }
            Err(detail) if is_player_unavailable_error(&detail) => {
                let mut persisted = persisted_lock.write().await;
                if let Some(item) = persisted.queue.iter_mut().find(|i| i.id == candidate.id) {
                    item.handoff_state = QueueHandoffState::FailedDispatch;
                    item.handoff_note = Some(detail.clone());
                    item.handoff_updated_at = Some(crate::models::now_iso());
                    outcome.changed = true;
                }
                outcome.player_unavailable = Some((track.title, detail));
                return outcome;
            }
            Err(detail) => {
                let explicit_restricted = is_content_restriction_error(&detail, track.explicit);
                let clear_note = if explicit_restricted {
                    format!(
                        "O Apple Music recusou tocar \"{}\" — {} por restrição de conteúdo na conta. Escolha outra versão ou remova.",
                        track.title, track.artist_name
                    )
                } else {
                    format!(
                        "Não foi possível tocar \"{}\" — {} ({detail}). Escolha outra versão ou remova.",
                        track.title, track.artist_name
                    )
                };

                let moved = {
                    let mut persisted = persisted_lock.write().await;
                    let PersistedState {
                        queue,
                        needs_attention,
                        ..
                    } = &mut *persisted;
                    sideline_item_to_attention(
                        queue,
                        needs_attention,
                        &candidate.id,
                        clear_note.clone(),
                        explicit_restricted,
                    )
                };

                if let Some(item) = moved {
                    outcome.changed = true;
                    outcome.sidelined.push(SidelinedNotice {
                        item,
                        reason: clear_note,
                        explicit_restricted,
                    });
                }
                // Loop continues immediately to dispatch the next song in the queue!
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{QueueTier, TrackMatch};

    fn make_song(idx: usize, user: &str, track_id: &str) -> QueueItem {
        let track = TrackMatch {
            id: track_id.to_string(),
            title: format!("Música {idx}"),
            artist_name: format!("Artista {idx}"),
            album_name: "Álbum".to_string(),
            duration_ms: Some(180_000),
            url: format!("https://music.apple.com/br/song/{track_id}"),
            artwork_url: None,
            explicit: false,
            is_cleaned: false,
        };
        let mut item = queue_engine::build_queue_item_with_tier(
            user,
            &format!("musica {idx}"),
            "twitch",
            QueueTier::Normal,
            None,
            Some(track),
            Some(0.95),
        );
        item.id = format!("q{idx}");
        item
    }

    #[tokio::test]
    async fn six_songs_with_invalid_third_sidelines_third_notifies_chat_and_plays_four_five_six() {
        let mut initial = PersistedState::default();
        initial.settings.player.auto_queue = true;
        initial.queue = vec![
            make_song(1, "user1", "song-1"),
            make_song(2, "user2", "song-2"),
            make_song(3, "user3", "invalid-song-3"),
            make_song(4, "user4", "song-4"),
            make_song(5, "user5", "song-5"),
            make_song(6, "user6", "song-6"),
        ];

        let state = tokio::sync::RwLock::new(initial);
        let mut played_order: Vec<String> = Vec::new();
        let mut chat_notices: Vec<String> = Vec::new();

        // Simulate the full playback lifecycle until the active queue is empty.
        for _ in 0..10 {
            let outcome = advance_queue_with(&state, |track_id| {
                let id = track_id.to_string();
                async move {
                    if id == "invalid-song-3" {
                        Err("Track unavailable in Apple Music catalog".to_string())
                    } else {
                        Ok(format!("Queued {id}"))
                    }
                }
            })
            .await;

            for s in &outcome.sidelined {
                chat_notices.push(format_attention_chat_notice(&s.item));
            }

            // Retire the song that was confirmed SentToPlayer (simulating playback start).
            let mut persisted = state.write().await;
            if let Some(front) = persisted.queue.first() {
                if front.handoff_state == QueueHandoffState::SentToPlayer {
                    let retired = persisted.queue.remove(0);
                    played_order.push(retired.track.unwrap().id);
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        // Songs 1, 2, 4, 5, 6 MUST all play in order; song 3 MUST NOT block the queue!
        assert_eq!(
            played_order,
            vec!["song-1", "song-2", "song-4", "song-5", "song-6"]
        );

        let persisted = state.read().await;
        assert!(persisted.queue.is_empty(), "active queue should be fully drained");
        assert_eq!(persisted.needs_attention.len(), 1);
        assert_eq!(persisted.needs_attention[0].id, "q3");
        assert_eq!(persisted.needs_attention[0].requested_by, "user3");
        assert_eq!(chat_notices.len(), 1);
        assert!(chat_notices[0].contains("@user3"));
        assert!(chat_notices[0].contains("Precisa de atenção"));
        drop(persisted);

        // Now streamer picks the right version for q3 from "Precisa de atenção" -> it returns to queue and plays!
        let fixed_track = TrackMatch {
            id: "song-3-fixed".to_string(),
            title: "Música 3 (Versão Certa)".to_string(),
            artist_name: "Artista 3".to_string(),
            album_name: "Álbum".to_string(),
            duration_ms: Some(190_000),
            url: "https://music.apple.com/br/song/song-3-fixed".to_string(),
            artwork_url: None,
            explicit: false,
            is_cleaned: false,
        };
        {
            let mut persisted = state.write().await;
            let PersistedState {
                queue,
                needs_attention,
                ..
            } = &mut *persisted;
            restore_item_from_attention(queue, needs_attention, "q3", Some(fixed_track)).unwrap();
        }

        let outcome = advance_queue_with(&state, |track_id| {
            let id = track_id.to_string();
            async move { Ok(format!("Queued {id}")) }
        })
        .await;
        assert!(outcome.dispatched.is_some());
        let persisted = state.read().await;
        assert!(persisted.needs_attention.is_empty());
        assert_eq!(persisted.queue.len(), 1);
        assert_eq!(persisted.queue[0].handoff_state, QueueHandoffState::SentToPlayer);
        assert_eq!(
            persisted.queue[0].track.as_ref().unwrap().id,
            "song-3-fixed"
        );
    }

    #[tokio::test]
    async fn unmatched_third_song_in_queue_is_sidelined_and_four_five_six_play() {
        let mut initial = PersistedState::default();
        initial.settings.player.auto_queue = true;
        let mut unmatched = queue_engine::build_queue_item_with_tier(
            "user3",
            "musica inexistente",
            "twitch",
            QueueTier::Normal,
            None,
            None,
            None,
        );
        unmatched.id = "q3".to_string();

        initial.queue = vec![
            make_song(1, "user1", "song-1"),
            make_song(2, "user2", "song-2"),
            unmatched,
            make_song(4, "user4", "song-4"),
            make_song(5, "user5", "song-5"),
            make_song(6, "user6", "song-6"),
        ];

        let state = tokio::sync::RwLock::new(initial);
        let mut played = Vec::new();
        for _ in 0..10 {
            let _ = advance_queue_with(&state, |id| {
                let id = id.to_string();
                async move { Ok(format!("ok:{id}")) }
            })
            .await;
            let mut persisted = state.write().await;
            if persisted
                .queue
                .first()
                .is_some_and(|i| i.handoff_state == QueueHandoffState::SentToPlayer)
            {
                let item = persisted.queue.remove(0);
                played.push(item.track.unwrap().id);
            } else {
                break;
            }
        }

        assert_eq!(played, vec!["song-1", "song-2", "song-4", "song-5", "song-6"]);
        let persisted = state.read().await;
        assert!(persisted.queue.is_empty());
        assert_eq!(persisted.needs_attention.len(), 1);
        assert_eq!(persisted.needs_attention[0].id, "q3");
    }

    #[test]
    fn channel_points_in_needs_attention_holds_redemption_for_fulfill_on_pick_and_refund_on_remove() {
        let mut queue: Vec<QueueItem> = Vec::new();
        let mut needs_attention: Vec<QueueItem> = Vec::new();

        // Request 1: Channel Points request in Precisa de atenção -> streamer picks an option -> fulfilled!
        let mut cp_pick = queue_engine::build_queue_item(
            "viewer_pick",
            "Stay",
            "channel-points",
            None,
            None,
        );
        cp_pick.id = "cp-1".to_string();
        cp_pick.requires_manual_review = true;
        cp_pick.handoff_state = QueueHandoffState::ManualReview;
        cp_pick.suggestions = vec![TrackMatch {
            id: "track-rihanna".to_string(),
            title: "Stay".to_string(),
            artist_name: "Rihanna".to_string(),
            album_name: "Unapologetic".to_string(),
            duration_ms: Some(240_000),
            url: "https://music.apple.com/br/song/track-rihanna".to_string(),
            artwork_url: None,
            explicit: false,
            is_cleaned: false,
        }];
        cp_pick.pending_redemption = Some(crate::models::PendingRedemption {
            broadcaster_id: "b1".to_string(),
            reward_id: "rw1".to_string(),
            redemption_id: "red-pick-1".to_string(),
            user_login: "viewer_pick".to_string(),
        });

        // Request 2: Channel Points request in Precisa de atenção -> streamer removes it -> refunded!
        let mut cp_remove = queue_engine::build_queue_item(
            "viewer_rm",
            "Musica Errada",
            "channel-points",
            None,
            None,
        );
        cp_remove.id = "cp-2".to_string();
        cp_remove.requires_manual_review = true;
        cp_remove.handoff_state = QueueHandoffState::ManualReview;
        cp_remove.pending_redemption = Some(crate::models::PendingRedemption {
            broadcaster_id: "b1".to_string(),
            reward_id: "rw1".to_string(),
            redemption_id: "red-rm-2".to_string(),
            user_login: "viewer_rm".to_string(),
        });

        needs_attention.push(cp_pick);
        needs_attention.push(cp_remove);

        // Streamer chooses suggestion #1 for cp-1:
        let chosen_track = needs_attention[0].suggestions[0].clone();
        let restored = restore_item_from_attention(
            &mut queue,
            &mut needs_attention,
            "cp-1",
            Some(chosen_track),
        )
        .expect("cp-1 should be restored");
        // Returned item carries the pending redemption so approve_request fulfills it on Twitch:
        assert_eq!(
            restored.pending_redemption.as_ref().map(|p| p.redemption_id.as_str()),
            Some("red-pick-1")
        );
        // Queued copy has track matched, suggestions cleared, and no lingering pending redemption:
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].id, "cp-1");
        assert!(queue[0].suggestions.is_empty());
        assert!(queue[0].pending_redemption.is_none());

        // Streamer removes cp-2 from Precisa de atenção:
        let removed_pos = needs_attention.iter().position(|i| i.id == "cp-2").unwrap();
        let removed_item = needs_attention.remove(removed_pos);
        // Removed item carries the pending redemption so remove_request cancels/refunds it on Twitch:
        assert_eq!(
            removed_item.pending_redemption.as_ref().map(|p| p.redemption_id.as_str()),
            Some("red-rm-2")
        );
        assert!(needs_attention.is_empty());
    }
}

