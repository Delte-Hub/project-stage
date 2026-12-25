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
            return CommandResult::error(message);
        }

        let mut track = None;
        let mut match_confidence = None;
        match self
            .apple_catalog
            .search_top_track_with_policy(
                query,
                &snapshot.settings.apple_music,
                snapshot.settings.moderation.block_explicit && !is_privileged,
            )
            .await
        {
            Ok(found) => {
                if let Some(found_track) = found {
                    if let Err(message) = queue_engine::ensure_track_allowed(
                        &snapshot.queue,
                        &snapshot.settings,
                        &found_track,
                        is_privileged,
                    ) {
                        return CommandResult::error(message);
                    }
                    match_confidence = Some(queue_engine::estimate_match_confidence(
                        query,
                        &found_track.title,
                        &found_track.artist_name,
                    ));
                    track = Some(found_track);
                } else {
                    self.add_log(
                        LogLevel::Info,
                        format!(
                            "Nenhuma faixa encontrada no Apple Music para \"{query}\". Enviando para revisão manual."
                        ),
                    )
                    .await;
                }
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
                return CommandResult::error(message);
            }
            inserted_position = queue_engine::insert_with_priority(&mut persisted.queue, request.clone()) + 1;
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
            CommandResult::ok(format!(
                "Na fila (#{inserted_position}{tier_suffix}): {} — {}.",
                track.title, track.artist_name
            ))
        } else {
            self.add_log(
                LogLevel::Info,
                format!("Pedido \"{query}\" de {requested_by} aguardando revisão manual."),
            )
            .await;
            CommandResult::ok(format!(
                "Pedido \"{query}\" enviado para revisão manual no Apple Music."
            ))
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
            queue_engine::insert_with_priority(&mut persisted.queue, request.clone()) + 1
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
            CommandResult::ok(format!(
                "Pedido pago \"{query}\" adicionado para revisão manual (#{inserted_position})."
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
        let removed = {
            let mut persisted = self.persisted.write().await;
            let removed = persisted.queue.iter().find(|item| item.id == id).cloned();
            persisted.queue.retain(|item| item.id != id);
            removed
        };
        if let Some(item) = removed {
            self.withdraw_from_player(&item).await;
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
            queue_engine::remove_latest_request_by_user(&mut persisted.queue, requested_by)
        };

        match removed {
            Some(item) => {
                self.withdraw_from_player(&item).await;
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
        self.promote_front_request(reason).await;

        let request = {
            let persisted = self.persisted.read().await;
            let settings = persisted.settings.clone();
            let Some(request) = persisted.queue.first().cloned() else {
                return;
            };

            if !settings.player.auto_queue
                || request.resolution != crate::models::ResolutionStatus::Matched
                || request.track.is_none()
                || request.requires_manual_review
                || !matches!(
                    request.handoff_state,
                    QueueHandoffState::PendingMatch | QueueHandoffState::ReadyToSend
                )
            {
                return;
            }

            request
        };

        {
            let mut runtime = self.runtime.write().await;
            // While Listen together plays another streamer's music, requests
            // wait in the queue; the next followed song would replace them.
            if runtime.auto_handoff_in_flight || runtime.listen.phase != "off" {
                return;
            }
            runtime.auto_handoff_in_flight = true;
        }

        let track = request.track.as_ref().expect("auto mode requires a track");
        let outcome = self.player_bridge.dispatch_track(&self.handle, &track.id).await;

        let (ok, detail) = match &outcome {
            Ok(summary) => (true, summary.clone()),
            Err(error) => (false, error.to_string()),
        };
        self.add_log(
            if ok { LogLevel::Info } else { LogLevel::Warn },
            format!(
                "Auto-queue dispatch for \"{}\" after {}: {}",
                track.title, reason, detail
            ),
        )
        .await;

        self.update_request_handoff(
            &request.id,
            if ok {
                QueueHandoffState::SentToPlayer
            } else {
                QueueHandoffState::FailedDispatch
            },
            Some(detail),
        )
        .await;

        let mut runtime = self.runtime.write().await;
        runtime.auto_handoff_in_flight = false;
    }

    /// Keeps the front request's manual-review flag in sync. A matched
    /// request with no manual review simply stays PendingMatch until it is
    /// dispatched (auto-queue or the manual "send now" action); there is no
    /// separate ReadyToSend staging step to promote it into.
    pub(super) async fn promote_front_request(&self, _reason: &str) {
        let mut changed = false;
        {
            let mut persisted = self.persisted.write().await;
            let Some(front) = persisted.queue.first_mut() else {
                return;
            };

            if (front.track.is_none() || front.resolution == ResolutionStatus::ManualReview)
                && (front.handoff_state != QueueHandoffState::ManualReview
                    || !front.requires_manual_review)
            {
                front.handoff_state = QueueHandoffState::ManualReview;
                front.requires_manual_review = true;
                front.handoff_note =
                    Some("Manual review required before this request can be sent.".to_string());
                front.handoff_updated_at = Some(crate::models::now_iso());
                changed = true;
            }
        }

        if changed {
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
                anyhow::bail!("No request is ready to dispatch.");
            };

            if request.track.is_none() || request.requires_manual_review {
                anyhow::bail!("The front request still needs a matched Apple Music track.");
            }

            if !matches!(
                request.handoff_state,
                QueueHandoffState::PendingMatch
                    | QueueHandoffState::ReadyToSend
                    | QueueHandoffState::FailedDispatch
            ) {
                anyhow::bail!("The front request cannot be dispatched right now.");
            }

            request
        };

        let track = request.track.as_ref().expect("dispatch requires a track");
        let outcome = self.player_bridge.dispatch_track(&self.handle, &track.id).await;

        let (ok, detail) = match &outcome {
            Ok(summary) => (true, summary.clone()),
            Err(error) => (false, error.to_string()),
        };

        let is_content_restricted = !ok && is_content_restriction_error(&detail, track.explicit);
        if is_content_restricted {
            let clear_note = format!(
                "O Apple Music recusou tocar \"{}\" — {} por restrição de conteúdo na sua conta (faixa explícita/classificação etária). Verifique as restrições de conteúdo da conta Apple ou escolha outra versão.",
                track.title, track.artist_name
            );
            {
                let mut persisted = self.persisted.write().await;
                if let Some(item) = persisted.queue.iter_mut().find(|item| item.id == request.id) {
                    item.resolution = ResolutionStatus::ManualReview;
                    item.requires_manual_review = true;
                    item.explicit_restricted = true;
                    item.handoff_state = QueueHandoffState::ManualReview;
                    item.handoff_note = Some(clear_note.clone());
                    item.handoff_updated_at = Some(crate::models::now_iso());
                }
            }
            let _ = self.save_persisted().await;
            self.add_log(LogLevel::Warn, clear_note.clone()).await;
            self.raise_alert(crate::models::Alert {
                id: "apple-content-restriction".to_string(),
                tone: crate::models::AlertTone::Warn,
                title: "Apple Music recusou faixa por restrição de conteúdo".to_string(),
                detail: clear_note.clone(),
                action: None,
            })
            .await;
            self.emit_state().await;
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
            self.persisted
                .read()
                .await
                .queue
                .first()
                .map(|item| item.id.clone())
                .ok_or_else(|| anyhow!("No request is available to approve."))?
        };

        {
            let mut persisted = self.persisted.write().await;
            let item = persisted
                .queue
                .iter_mut()
                .find(|item| item.id == target_id)
                .ok_or_else(|| anyhow!("The selected request no longer exists."))?;

            if let Some(track) = payload.track.clone() {
                item.track = Some(track.clone());
                item.resolution = ResolutionStatus::Matched;
                item.resolved_track_url = Some(track.url.clone());
                item.match_confidence = Some(queue_engine::estimate_match_confidence(
                    &item.query,
                    &track.title,
                    &track.artist_name,
                ));
            }

            if item.track.is_none() {
                anyhow::bail!("Approve requires a matched Apple Music track.");
            }

            item.requires_manual_review = false;
            item.handoff_state = QueueHandoffState::ReadyToSend;
            item.handoff_note = Some("Matched and ready to dispatch into Apple Music.".to_string());
            item.handoff_updated_at = Some(crate::models::now_iso());
        }

        self.save_persisted().await?;
        self.emit_state().await;
        self.ensure_queue_progress("request approved").await;
        Ok(self.snapshot().await)
    }

    pub async fn send_request_to_manual_review(self: &Arc<Self>, id: &str) -> Result<AppState> {
        {
            let mut persisted = self.persisted.write().await;
            let item = persisted
                .queue
                .iter_mut()
                .find(|item| item.id == id)
                .ok_or_else(|| anyhow!("The selected request no longer exists."))?;
            item.resolution = ResolutionStatus::ManualReview;
            item.requires_manual_review = true;
            item.handoff_state = QueueHandoffState::ManualReview;
            item.handoff_note =
                Some("Manual review requested before this can be sent.".to_string());
            item.handoff_updated_at = Some(crate::models::now_iso());
        }

        self.save_persisted().await?;
        self.emit_state().await;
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
            Some(id) => persisted.queue.iter().find(|item| item.id == id).cloned(),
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
        self.history.lock().await.retrospective(kind, year, month)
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
