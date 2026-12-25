//! PixGG & Bits paid requests intake and manual approval ("Pedidos pagos").
//!
//! Workflow:
//! 1. Donations (PixGG >= min_pix_brl) or Cheers (Bits >= min_bits) containing
//!    the configured request command (`!sr`) resolve the track and enter
//!    `persisted.paid_requests` ("Pedidos pagos").
//! 2. Below minimum -> silently ignored as paid request (never shames donors in chat).
//! 3. Only when the streamer clicks "Adicionar" does a paid request enter the
//!    active queue (cutting the line with tier PixGg > Bits > SubVip > Normal).

use crate::{
    models::{
        LogLevel, PaidRequest, PaidRequestSource, PixggStatus, QueueTier, now_iso,
    },
    services::pixgg::{self, PixDonation, PixggEvent},
};

use super::*;

const MAX_SEEN_PAID_IDS: usize = 256;

impl AppContext {
    pub async fn save_pixgg_widget_url(self: &Arc<Self>, raw_url: &str) -> Result<AppState> {
        let trimmed = raw_url.trim();
        if !trimmed.is_empty() {
            // Validate strictly before storing (HTTPS + pixgg.com + valid key).
            pixgg::extract_widget_key(trimmed)?;
        }
        {
            let mut persisted = self.persisted.write().await;
            persisted.secrets.pixgg_widget_url = trimmed.to_string();
        }
        self.save_persisted().await?;
        self.sync_pixgg_listener().await;
        self.emit_state().await;
        Ok(self.snapshot().await)
    }

    pub async fn sync_pixgg_listener(self: &Arc<Self>) {
        if let Some(task) = self.pixgg_task.lock().await.take() {
            task.abort();
        }

        let (enabled, widget_url) = {
            let persisted = self.persisted.read().await;
            (
                persisted.settings.paid.pixgg_enabled,
                persisted.secrets.pixgg_widget_url.clone(),
            )
        };

        let configured = !widget_url.trim().is_empty();
        let masked_url = pixgg::mask_widget_url(&widget_url);

        if !configured {
            self.set_pixgg_status(PixggStatus {
                configured: false,
                masked_url: String::new(),
                phase: "off".to_string(),
                detail: "Cole a URL privada do widget de alertas do PixGG em Ajustes.".to_string(),
            })
            .await;
            return;
        }

        if !enabled {
            self.set_pixgg_status(PixggStatus {
                configured: true,
                masked_url,
                phase: "off".to_string(),
                detail: "Pedidos pagos via PixGG estão pausados em Ajustes.".to_string(),
            })
            .await;
            return;
        }

        self.set_pixgg_status(PixggStatus {
            configured: true,
            masked_url: masked_url.clone(),
            phase: "connecting".to_string(),
            detail: "Conectando ao widget de alertas do PixGG...".to_string(),
        })
        .await;

        let (tx, mut rx) = mpsc::unbounded_channel::<PixggEvent>();
        let listener_url = widget_url.clone();
        let listener_handle = tauri::async_runtime::spawn(async move {
            pixgg::run_listener(listener_url, tx).await;
        });

        let context = Arc::clone(self);
        let worker_handle = tauri::async_runtime::spawn(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    PixggEvent::Status { phase, detail } => {
                        context
                            .set_pixgg_status(PixggStatus {
                                configured: true,
                                masked_url: masked_url.clone(),
                                phase: phase.to_string(),
                                detail,
                            })
                            .await;
                    }
                    PixggEvent::Donation(donation) => {
                        context.handle_pixgg_donation(donation).await;
                    }
                }
            }
            listener_handle.abort();
        });

        *self.pixgg_task.lock().await = Some(worker_handle);
    }

    async fn set_pixgg_status(&self, status: PixggStatus) {
        self.runtime.write().await.pixgg = status;
        self.emit_state().await;
    }

    fn first_paid_sighting(&self, key: &str) -> bool {
        if key.trim().is_empty() {
            return true;
        }
        let mut seen = self
            .seen_paid_events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if seen.iter().any(|item| item == key) {
            return false;
        }
        if seen.len() >= MAX_SEEN_PAID_IDS {
            seen.pop_front();
        }
        seen.push_back(key.to_string());
        true
    }

    pub async fn handle_pixgg_donation(self: &Arc<Self>, donation: PixDonation) {
        let settings = self.current_settings().await;
        if !settings.paid.pixgg_enabled {
            return;
        }
        if !donation.transaction_id.trim().is_empty()
            && !self.first_paid_sighting(&format!("pixgg:{}", donation.transaction_id))
        {
            return;
        }

        // Below minimum: silently ignored (no embarrassment in chat).
        if donation.amount + 0.0001 < settings.paid.min_pix_brl {
            self.add_log(
                LogLevel::Info,
                format!(
                    "PixGG de {} (R$ {:.2}) abaixo do mínimo (R$ {:.2}): ignorado sem entrar em Pedidos pagos.",
                    donation.nickname, donation.amount, settings.paid.min_pix_brl
                ),
            )
            .await;
            return;
        }

        let Some(query) = pixgg::extract_paid_request_query(
            &settings.twitch.request_command,
            &donation.message,
            false,
        ) else {
            return;
        };

        let (track, blocked_reason) = self.resolve_candidate_for_paid(&query, &settings).await;
        let entry = PaidRequest {
            id: uuid::Uuid::new_v4().to_string(),
            source: Some(PaidRequestSource::PixGg),
            donor_name: donation.nickname.clone(),
            amount_brl: Some(donation.amount),
            bits: None,
            raw_message: donation.message.clone(),
            query: query.clone(),
            track,
            blocked_reason,
            created_at: now_iso(),
        };

        self.persisted.write().await.paid_requests.push(entry);
        let _ = self.save_persisted().await;
        self.add_log(
            LogLevel::Info,
            format!(
                "Novo pedido pago (PixGG R$ {:.2}) de {}: \"{}\" — aguardando clique em Adicionar.",
                donation.amount, donation.nickname, query
            ),
        )
        .await;
        self.emit_state().await;
    }

    pub async fn submit_paid_request_bits(
        self: &Arc<Self>,
        donor_name: &str,
        bits: u32,
        raw_message: &str,
        query: &str,
        msg_id: Option<&str>,
    ) {
        let settings = self.current_settings().await;
        if !settings.paid.bits_enabled || bits < settings.paid.min_bits {
            return;
        }
        let dedup_key = msg_id
            .map(|id| format!("bits:{id}"))
            .unwrap_or_else(|| {
                format!(
                    "bits:{}:{}:{}",
                    donor_name.to_lowercase(),
                    bits,
                    query.to_lowercase()
                )
            });
        if !self.first_paid_sighting(&dedup_key) {
            return;
        }

        let (track, blocked_reason) = self.resolve_candidate_for_paid(query, &settings).await;
        let entry = PaidRequest {
            id: uuid::Uuid::new_v4().to_string(),
            source: Some(PaidRequestSource::Bits),
            donor_name: donor_name.to_string(),
            amount_brl: None,
            bits: Some(bits),
            raw_message: raw_message.to_string(),
            query: query.to_string(),
            track,
            blocked_reason,
            created_at: now_iso(),
        };

        self.persisted.write().await.paid_requests.push(entry);
        let _ = self.save_persisted().await;
        self.add_log(
            LogLevel::Info,
            format!(
                "Novo pedido pago ({bits} bits) de @{donor_name}: \"{query}\" — aguardando clique em Adicionar."
            ),
        )
        .await;
        self.emit_state().await;
    }

    /// Streamer explicitly clicked "Adicionar" on a Paid Request -> inserts
    /// cutting the line (`PixGg > Bits > SubVip > Normal`).
    pub async fn approve_paid_request(self: &Arc<Self>, id: &str) -> Result<AppState> {
        let paid = {
            let mut persisted = self.persisted.write().await;
            let Some(pos) = persisted.paid_requests.iter().position(|item| item.id == id) else {
                return Err(anyhow!("Pedido pago não encontrado."));
            };
            persisted.paid_requests.remove(pos)
        };

        let (source, tier, amount_label) = match paid.source.unwrap_or(PaidRequestSource::PixGg) {
            PaidRequestSource::PixGg => (
                "pixgg",
                QueueTier::PixGg,
                paid.amount_brl.map(|v| format!("Pix R$ {:.2}", v).replace('.', ",")),
            ),
            PaidRequestSource::Bits => (
                "bits",
                QueueTier::Bits,
                paid.bits.map(|b| format!("{b} bits")),
            ),
        };

        let result = self
            .enqueue_approved_paid_request(
                &paid.donor_name,
                &paid.query,
                paid.track,
                source,
                tier,
                amount_label,
            )
            .await;

        let _ = self.save_persisted().await;
        self.add_log(
            if result.ok { LogLevel::Info } else { LogLevel::Warn },
            format!(
                "Pedido pago de {} aprovado pelo streamer: {}",
                paid.donor_name, result.message
            ),
        )
        .await;
        self.emit_state().await;
        Ok(self.snapshot().await)
    }

    pub async fn dismiss_paid_request(&self, id: &str) -> AppState {
        let removed = {
            let mut persisted = self.persisted.write().await;
            let found = persisted.paid_requests.iter().find(|i| i.id == id).cloned();
            persisted.paid_requests.retain(|i| i.id != id);
            found
        };
        if let Some(item) = removed {
            let _ = self.save_persisted().await;
            self.add_log(
                LogLevel::Info,
                format!("Pedido pago de {} dispensado.", item.donor_name),
            )
            .await;
            self.emit_state().await;
        }
        self.snapshot().await
    }
}
