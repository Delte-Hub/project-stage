use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    models::{
        compact_log_message, AppSettings, AuthState, LegacyImportStatus, LogEntry, PersistedState,
        QueueHandoffState, QueueItem, SecretVault, StorageInfo, StorageMode, TrackMatch,
    },
    services::secret_store,
};

/// Per-PC DPAPI-encrypted credentials stored outside the OneDrive portable folder
/// (in `%LOCALAPPDATA%\ProjectStage\credentials.json`) so syncing `data/state.json`
/// and `data/history.json` across two PCs via OneDrive never logs either PC out.
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
struct LocalCredentials {
    auth: AuthState,
    legacy_oauth_token: String,
    secrets: SecretVault,
}

pub struct SettingsStore {
    pub data_dir: PathBuf,
    pub state_file: PathBuf,
    pub credentials_file: PathBuf,
    pub diagnostics_dir: PathBuf,
    pub runtime_log_file: PathBuf,
    pub storage: StorageInfo,
    log_handle: Mutex<Option<fs::File>>,
}

/// Where persisted state lives, detached from the store so a save can move
/// onto a blocking thread.
pub struct StateTarget {
    data_dir: PathBuf,
    state_file: PathBuf,
    credentials_file: PathBuf,
}

impl StateTarget {
    /// Writes portable state atomically to `data/state.json` (safe for OneDrive
    /// sync across PCs — zero machine-bound DPAPI secrets) and writes per-PC
    /// DPAPI-encrypted credentials atomically to `credentials.json`.
    pub fn save(&self, state: &PersistedState) -> Result<()> {
        fs::create_dir_all(&self.data_dir)?;

        // 1) Save per-PC DPAPI-encrypted credentials locally (outside OneDrive).
        let mut creds = LocalCredentials {
            auth: state.auth.clone(),
            legacy_oauth_token: state.settings.twitch.oauth_token.clone(),
            secrets: state.secrets.clone(),
        };
        protect_local_credentials(&mut creds);
        if let Some(parent) = self.credentials_file.parent() {
            fs::create_dir_all(parent)?;
        }
        let cred_bytes = serde_json::to_vec_pretty(&creds)?;
        let cred_tmp = self.credentials_file.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&cred_tmp)?;
            file.write_all(&cred_bytes)?;
            file.sync_all()?;
        }
        fs::rename(&cred_tmp, &self.credentials_file)?;

        // 2) Save portable, credential-free state to data/state.json (OneDrive-safe).
        let mut on_disk = state.clone();
        on_disk.auth = AuthState::default();
        on_disk.settings.twitch.oauth_token.clear();
        on_disk.secrets = SecretVault::default();
        let bytes = serde_json::to_vec_pretty(&on_disk)?;
        let temp = self.state_file.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        fs::rename(&temp, &self.state_file)?;
        Ok(())
    }
}

impl SettingsStore {
    pub fn resolve() -> Result<Self> {
        let executable_dir = env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .or_else(|| env::current_dir().ok())
            .context("unable to resolve application directory")?;

        let portable_dir = executable_dir.join("data");
        let (data_dir, mode, warning) = if is_writable_dir(&portable_dir) {
            (portable_dir, StorageMode::Portable, None)
        } else {
            let fallback_base = dirs::data_local_dir().unwrap_or_else(|| executable_dir.clone());
            let fallback_dir = fallback_base.join(crate::branding::APP_NAME);
            fs::create_dir_all(&fallback_dir)?;
            (
                fallback_dir,
                StorageMode::Fallback,
                Some(format!(
                    "A pasta ao lado do app não permite escrita; {} salvou os dados em Local AppData.",
                    crate::branding::APP_NAME
                )),
            )
        };

        let local_creds_dir = dirs::data_local_dir()
            .unwrap_or_else(|| data_dir.clone())
            .join("ProjectStage");
        let _ = fs::create_dir_all(&local_creds_dir);
        let credentials_file = local_creds_dir.join("credentials.json");

        let diagnostics_dir = data_dir.join("diagnostics");
        fs::create_dir_all(&diagnostics_dir)?;

        let store = Self {
            state_file: data_dir.join("state.json"),
            credentials_file,
            runtime_log_file: diagnostics_dir.join("runtime.log"),
            storage: StorageInfo {
                mode,
                data_dir: data_dir.display().to_string(),
                warning,
            },
            data_dir,
            diagnostics_dir,
            log_handle: Mutex::new(None),
        };
        store.rotate_runtime_log();
        Ok(store)
    }

    fn backup_file(&self) -> PathBuf {
        self.state_file.with_extension("json.bak")
    }

    /// Loads persisted state, merging per-PC local credentials and migrating
    /// legacy inline credentials automatically so OneDrive sync never logs out
    /// another PC.
    pub fn load_persisted_state(&mut self) -> PersistedState {
        let mut state = if !self.state_file.exists() {
            PersistedState::default()
        } else if let Some((loaded, legacy_secrets_readable)) = read_state_file(&self.state_file) {
            // Known-good: refresh the backup used for recovery next time.
            let _ = fs::copy(&self.state_file, self.backup_file());
            if !legacy_secrets_readable && !self.credentials_file.exists() {
                self.add_warning(
                    "Algumas credenciais salvas não puderam ser descriptografadas nesta conta do Windows (a pasta pode ter sido movida de outro PC). Faça login novamente na Twitch e revise a URL do PixGG.",
                );
            }
            loaded
        } else {
            let preserved = self.data_dir.join(format!(
                "state.corrupt-{}.json",
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ));
            let preserved_note = match fs::rename(&self.state_file, &preserved) {
                Ok(()) => format!(" O arquivo corrompido foi preservado em {}.", preserved.display()),
                Err(_) => String::new(),
            };

            let (recovered, message) = match read_state_file(&self.backup_file()) {
                Some((state, _)) => (
                    state,
                    format!(
                        "O arquivo de ajustes estava corrompido e {} restaurou o último backup válido.{preserved_note}",
                        crate::branding::APP_NAME
                    ),
                ),
                None => (
                    PersistedState::default(),
                    format!(
                        "O arquivo de ajustes estava corrompido e não havia backup; {} iniciou com os padrões.{preserved_note}",
                        crate::branding::APP_NAME
                    ),
                ),
            };
            self.add_warning(&message);
            recovered
        };

        // Load per-PC DPAPI credentials from %LOCALAPPDATA%\ProjectStage\credentials.json.
        if let Some((creds, creds_readable)) = read_local_credentials(&self.credentials_file) {
            state.auth = creds.auth;
            if !creds.legacy_oauth_token.is_empty() {
                state.settings.twitch.oauth_token = creds.legacy_oauth_token;
            }
            state.secrets = creds.secrets;
            if !creds_readable {
                self.add_warning(
                    "Algumas credenciais locais não puderam ser descriptografadas neste PC. Faça login novamente na Twitch e revise a URL do PixGG.",
                );
            }
        }

        ensure_control_token(&mut state);
        state
    }

    fn add_warning(&mut self, message: &str) {
        self.storage.warning = Some(match self.storage.warning.take() {
            Some(existing) => format!("{existing} {message}"),
            None => message.to_string(),
        });
    }

    pub fn save_persisted_state(&self, state: &PersistedState) -> Result<()> {
        self.state_target().save(state)
    }

    /// An owned handle to where state is saved, so a save can run on a
    /// blocking thread instead of stalling the async runtime.
    pub fn state_target(&self) -> StateTarget {
        StateTarget {
            data_dir: self.data_dir.clone(),
            state_file: self.state_file.clone(),
            credentials_file: self.credentials_file.clone(),
        }
    }

    /// Appends one line to runtime.log. The file handle is opened once and
    /// kept: opening a file per line is slow on Windows (antivirus scans every
    /// open) and this runs for every log entry.
    pub fn append_runtime_log(&self, line: &str) -> Result<()> {
        let mut handle = self
            .log_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if handle.is_none() {
            fs::create_dir_all(&self.diagnostics_dir)?;
            *handle = Some(
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.runtime_log_file)?,
            );
        }
        let result = writeln!(handle.as_mut().expect("opened above"), "{line}");
        if result.is_err() {
            // Reopen on the next line rather than failing forever.
            *handle = None;
        }
        Ok(result?)
    }

    /// Keeps runtime.log bounded. It is appended to for as long as the app
    /// runs and was never trimmed, so it grew without limit across streams.
    fn rotate_runtime_log(&self) {
        const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
        let too_big = fs::metadata(&self.runtime_log_file)
            .map(|meta| meta.len() > MAX_LOG_BYTES)
            .unwrap_or(false);
        if too_big {
            let previous = self.runtime_log_file.with_extension("log.1");
            let _ = fs::remove_file(&previous);
            let _ = fs::rename(&self.runtime_log_file, previous);
        }
    }

    pub fn detect_legacy_import(&self) -> LegacyImportStatus {
        let source_path = legacy_candidates().into_iter().find(|path| path.exists());
        LegacyImportStatus {
            available: source_path.is_some(),
            imported: false,
            source_path: source_path.map(|path| path.display().to_string()),
            message: "Import available.".to_string(),
        }
    }

    pub fn import_legacy_state(&self) -> Result<Option<PersistedState>> {
        let source_path = match legacy_candidates().into_iter().find(|path| path.exists()) {
            Some(path) => path,
            None => return Ok(None),
        };

        let contents = fs::read_to_string(&source_path)
            .with_context(|| format!("unable to read legacy state at {}", source_path.display()))?;
        let legacy: LegacyState = serde_json::from_str(&contents).with_context(|| {
            format!("unable to parse legacy state at {}", source_path.display())
        })?;

        let current_settings = AppSettings::default();
        let mut settings = legacy.settings.into_current();
        settings.normalize();
        if settings.twitch.request_command.trim().is_empty() {
            settings.twitch.request_command = current_settings.twitch.request_command;
        }
        if settings.apple_music.storefront.trim().is_empty() {
            settings.apple_music.storefront = current_settings.apple_music.storefront;
        }

        let queue = legacy
            .queue
            .into_iter()
            .map(|item| item.into_current())
            .collect::<Vec<_>>();
        let logs = legacy
            .logs
            .into_iter()
            .take(80)
            .map(|entry| entry.into_current())
            .map(|mut entry| {
                entry.message = compact_log_message(&entry.message);
                entry
            })
            .collect::<Vec<_>>();

        let mut imported = PersistedState {
            settings,
            queue,
            needs_attention: Vec::new(),
            paid_requests: Vec::new(),
            logs,
            auth: Default::default(),
            channel_points: Default::default(),
            secrets: Default::default(),
        };
        ensure_control_token(&mut imported);
        Ok(Some(imported))
    }
}

/// Generates a 256-bit cryptographically random hex token (two OS-CSPRNG UUIDv4s).
pub fn generate_control_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

pub fn ensure_control_token(state: &mut PersistedState) {
    if state.secrets.control_token.trim().len() < 32 {
        state.secrets.control_token = generate_control_token();
    }
}

/// Parses a state file, returning `None` if it is missing or unreadable.
/// The flag reports whether every saved credential could be decrypted.
fn read_state_file(path: &Path) -> Option<(PersistedState, bool)> {
    let contents = fs::read_to_string(path).ok()?;
    let mut state = serde_json::from_str::<PersistedState>(&contents).ok()?;
    let secrets_readable = reveal_secrets(&mut state);
    state.settings.normalize();
    state.logs = sanitize_logs(state.logs, 120);
    Some((state, secrets_readable))
}

/// Encrypts per-PC credentials before writing to `credentials.json`.
fn protect_local_credentials(creds: &mut LocalCredentials) {
    creds.legacy_oauth_token = secret_store::protect(&creds.legacy_oauth_token);
    for account in [&mut creds.auth.bot, &mut creds.auth.broadcaster]
        .into_iter()
        .flatten()
    {
        account.access_token = secret_store::protect(&account.access_token);
        account.refresh_token = secret_store::protect(&account.refresh_token);
    }
    creds.secrets.pixgg_widget_url = secret_store::protect(&creds.secrets.pixgg_widget_url);
    creds.secrets.control_token = secret_store::protect(&creds.secrets.control_token);
}

/// Loads and decrypts per-PC credentials from `credentials.json`.
fn read_local_credentials(path: &Path) -> Option<(LocalCredentials, bool)> {
    let contents = fs::read_to_string(path).ok()?;
    let mut creds = serde_json::from_str::<LocalCredentials>(&contents).ok()?;
    let mut all_readable = true;

    match secret_store::unprotect(&creds.legacy_oauth_token) {
        Ok(plain) => creds.legacy_oauth_token = plain,
        Err(_) => {
            creds.legacy_oauth_token.clear();
            all_readable = false;
        }
    }

    for account in [&mut creds.auth.bot, &mut creds.auth.broadcaster] {
        let Some(signed_in) = account.as_mut() else {
            continue;
        };
        let access = secret_store::unprotect(&signed_in.access_token);
        let refresh = secret_store::unprotect(&signed_in.refresh_token);
        match (access, refresh) {
            (Ok(access), Ok(refresh)) => {
                signed_in.access_token = access;
                signed_in.refresh_token = refresh;
            }
            _ => {
                *account = None;
                all_readable = false;
            }
        }
    }

    match secret_store::unprotect(&creds.secrets.pixgg_widget_url) {
        Ok(plain) => creds.secrets.pixgg_widget_url = plain,
        Err(_) => {
            creds.secrets.pixgg_widget_url.clear();
            all_readable = false;
        }
    }

    match secret_store::unprotect(&creds.secrets.control_token) {
        Ok(plain) => creds.secrets.control_token = plain,
        Err(_) => {
            creds.secrets.control_token.clear();
            all_readable = false;
        }
    }

    Some((creds, all_readable))
}

/// Decrypts legacy inline credential fields in `state.json` (used for automatic
/// one-time migration into per-PC `credentials.json`).
fn reveal_secrets(state: &mut PersistedState) -> bool {
    let mut all_readable = true;
    let token = &mut state.settings.twitch.oauth_token;
    match secret_store::unprotect(token) {
        Ok(plain) => *token = plain,
        Err(_) => {
            token.clear();
            all_readable = false;
        }
    }

    for account in [&mut state.auth.bot, &mut state.auth.broadcaster] {
        let Some(signed_in) = account.as_mut() else {
            continue;
        };
        let access = secret_store::unprotect(&signed_in.access_token);
        let refresh = secret_store::unprotect(&signed_in.refresh_token);
        match (access, refresh) {
            (Ok(access), Ok(refresh)) => {
                signed_in.access_token = access;
                signed_in.refresh_token = refresh;
            }
            // Half a credential is useless; drop the account so the UI asks
            // for a fresh sign-in instead of failing on every request.
            _ => {
                *account = None;
                all_readable = false;
            }
        }
    }

    match secret_store::unprotect(&state.secrets.pixgg_widget_url) {
        Ok(plain) => state.secrets.pixgg_widget_url = plain,
        Err(_) => {
            state.secrets.pixgg_widget_url.clear();
            all_readable = false;
        }
    }

    match secret_store::unprotect(&state.secrets.control_token) {
        Ok(plain) => state.secrets.control_token = plain,
        Err(_) => {
            state.secrets.control_token.clear();
            all_readable = false;
        }
    }

    all_readable
}

fn sanitize_logs(logs: Vec<LogEntry>, max_entries: usize) -> Vec<LogEntry> {
    logs.into_iter()
        .take(max_entries)
        .map(|mut entry| {
            entry.message = compact_log_message(&entry.message);
            entry
        })
        .collect()
}

fn is_writable_dir(path: &Path) -> bool {
    if fs::create_dir_all(path).is_err() {
        return false;
    }

    let test_file = path.join(".stage-write-check");
    let writable = fs::write(&test_file, b"ok").is_ok();
    let _ = fs::remove_file(test_file);
    writable
}

fn legacy_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Ok(appdata) = env::var("APPDATA") {
        candidates.push(
            PathBuf::from(&appdata)
                .join("AppleCrap")
                .join("song-requests.json"),
        );
        candidates.push(
            PathBuf::from(&appdata)
                .join("applecrap")
                .join("song-requests.json"),
        );
    }

    if let Ok(local_appdata) = env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(&local_appdata)
                .join("AppleCrap")
                .join("song-requests.json"),
        );
    }

    candidates
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyState {
    settings: LegacySettings,
    queue: Vec<LegacyQueueItem>,
    logs: Vec<LegacyLogEntry>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacySettings {
    twitch: LegacyTwitchSettings,
    request_limits: LegacyRequestLimits,
    apple_music: LegacyAppleMusicSettings,
}

impl LegacySettings {
    fn into_current(self) -> AppSettings {
        AppSettings {
            twitch: self.twitch.into_current(),
            request_limits: self.request_limits.into_current(),
            apple_music: self.apple_music.into_current(),
            player: Default::default(),
            overlay: Default::default(),
            channel_points: Default::default(),
            moderation: Default::default(),
            paid: Default::default(),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyTwitchSettings {
    channel: String,
    bot_username: String,
    oauth_token: String,
    request_command: String,
    auto_connect: bool,
}

impl LegacyTwitchSettings {
    fn into_current(self) -> crate::models::TwitchSettings {
        crate::models::TwitchSettings {
            channel: self.channel,
            bot_username: self.bot_username,
            oauth_token: self.oauth_token,
            request_command: self.request_command,
            client_id_override: String::new(),
            auto_connect: self.auto_connect,
            announce_songs: false,
            announce_in_bot_channel: false,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyRequestLimits {
    max_queue_size: u32,
    max_per_user: u32,
    allow_duplicates: bool,
    allow_links: bool,
    max_track_minutes: u32,
}

impl LegacyRequestLimits {
    fn into_current(self) -> crate::models::RequestLimits {
        let defaults = crate::models::RequestLimits::default();
        crate::models::RequestLimits {
            max_queue_size: if self.max_queue_size == 0 {
                defaults.max_queue_size
            } else {
                self.max_queue_size
            },
            max_per_user: if self.max_per_user == 0 {
                defaults.max_per_user
            } else {
                self.max_per_user
            },
            max_per_user_sub_vip: defaults.max_per_user_sub_vip,
            paid_extra_slots: defaults.paid_extra_slots,
            requests_open: true,
            allow_duplicates: self.allow_duplicates,
            allow_links: self.allow_links,
            max_track_minutes: if self.max_track_minutes == 0 {
                defaults.max_track_minutes
            } else {
                self.max_track_minutes
            },
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyAppleMusicSettings {
    storefront: String,
}

impl LegacyAppleMusicSettings {
    fn into_current(self) -> crate::models::AppleMusicSettings {
        let defaults = crate::models::AppleMusicSettings::default();
        crate::models::AppleMusicSettings {
            storefront: if self.storefront.trim().is_empty() {
                defaults.storefront
            } else {
                self.storefront
            },
            save_to_playlist: defaults.save_to_playlist,
            playlist_name: defaults.playlist_name,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyQueueItem {
    id: String,
    requested_by: String,
    query: String,
    submitted_at: String,
    source: String,
    resolution: crate::models::ResolutionStatus,
    track: Option<TrackMatch>,
}

impl LegacyQueueItem {
    fn into_current(self) -> QueueItem {
        let track = self.track;
        QueueItem {
            id: self.id,
            requested_by: self.requested_by,
            query: self.query,
            submitted_at: self.submitted_at,
            source: self.source,
            tier: crate::models::QueueTier::Normal,
            paid_amount_label: None,
            explicit_restricted: false,
            resolution: self.resolution,
            resolved_track_url: track.as_ref().map(|track| track.url.clone()),
            match_confidence: None,
            requires_manual_review: track.is_none(),
            handoff_state: if track.is_some() {
                QueueHandoffState::PendingMatch
            } else {
                QueueHandoffState::ManualReview
            },
            track,
            suggestions: Vec::new(),
            pending_redemption: None,
            handoff_note: None,
            handoff_updated_at: None,
            dispatched_at: None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LegacyLogEntry {
    id: String,
    level: crate::models::LogLevel,
    message: String,
    timestamp: String,
}

impl LegacyLogEntry {
    fn into_current(self) -> LogEntry {
        LogEntry {
            id: self.id,
            level: self.level,
            message: self.message,
            timestamp: self.timestamp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> SettingsStore {
        let dir = std::env::temp_dir().join(format!(
            "applecrap-store-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        SettingsStore {
            state_file: dir.join("state.json"),
            credentials_file: dir.join("local-credentials.json"),
            runtime_log_file: dir.join("runtime.log"),
            diagnostics_dir: dir.clone(),
            storage: StorageInfo::default(),
            data_dir: dir,
            log_handle: Mutex::new(None),
        }
    }

    fn configured_state() -> PersistedState {
        let mut state = PersistedState::default();
        state.settings.twitch.channel = "kerdylives".to_string();
        state.settings.twitch.bot_username = "kerdyknives".to_string();
        state
    }

    #[test]
    fn save_is_atomic_and_round_trips() {
        let mut store = temp_store("roundtrip");
        store.save_persisted_state(&configured_state()).unwrap();

        assert!(!store.state_file.with_extension("json.tmp").exists());
        let loaded = store.load_persisted_state();
        assert_eq!(loaded.settings.twitch.channel, "kerdylives");
        assert!(store.storage.warning.is_none());
    }

    // Regression: a truncated state.json used to silently reset every setting
    // and was then overwritten with defaults, destroying any chance of recovery.
    #[test]
    fn damaged_state_recovers_from_backup_and_is_preserved() {
        let mut store = temp_store("recover");
        store.save_persisted_state(&configured_state()).unwrap();
        // A clean load refreshes the backup.
        let _ = store.load_persisted_state();

        fs::write(&store.state_file, b"{\"settings\": {\"twitch\": ").unwrap();
        let loaded = store.load_persisted_state();

        assert_eq!(loaded.settings.twitch.channel, "kerdylives");
        assert!(store
            .storage
            .warning
            .as_deref()
            .unwrap()
            .contains("restaurou o último backup válido"));
        let preserved = fs::read_dir(&store.data_dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry.file_name().to_string_lossy().starts_with("state.corrupt-"));
        assert!(preserved, "damaged file must be kept for manual recovery");
    }

    #[cfg(windows)]
    #[test]
    fn token_is_encrypted_on_disk_and_restored_on_load() {
        let mut store = temp_store("secrets");
        let mut state = configured_state();
        state.settings.twitch.oauth_token = "oauth:supersecret".to_string();
        state.secrets.pixgg_widget_url = "https://pixgg.com/alerts/secret-key-999".to_string();
        state.secrets.control_token = "0123456789abcdef0123456789abcdef".to_string();
        store.save_persisted_state(&state).unwrap();

        let raw = fs::read_to_string(&store.state_file).unwrap();
        assert!(!raw.contains("supersecret"), "token must not be stored in plain text");
        assert!(!raw.contains("secret-key-999"), "pixgg URL must not be stored in plain text");
        assert!(!raw.contains("0123456789abcdef0123456789abcdef"), "control token must not be stored in plain text");

        let loaded = store.load_persisted_state();
        assert_eq!(loaded.settings.twitch.oauth_token, "oauth:supersecret");
        assert_eq!(loaded.secrets.pixgg_widget_url, "https://pixgg.com/alerts/secret-key-999");
        assert_eq!(loaded.secrets.control_token, "0123456789abcdef0123456789abcdef");
    }

    #[test]
    fn damaged_state_without_backup_warns_instead_of_silently_resetting() {
        let mut store = temp_store("nobackup");
        fs::write(&store.state_file, b"not json at all").unwrap();

        let loaded = store.load_persisted_state();

        assert_eq!(
            loaded.settings.twitch.channel,
            crate::branding::DEFAULT_CHANNEL
        );
        assert!(store
            .storage
            .warning
            .as_deref()
            .unwrap()
            .contains("não havia backup"));
        assert!(!store.state_file.exists(), "damaged file must be moved aside, not left to be overwritten");
    }

    #[test]
    fn custom_settings_and_limits_survive_close_and_reopen() {
        let mut store = temp_store("roundtrip-full");
        let mut state = configured_state();
        state.settings.twitch.channel = "delte__".to_string();
        state.settings.twitch.client_id_override = "customclient123456".to_string();
        state.settings.request_limits.max_per_user = 4;
        state.settings.request_limits.max_per_user_sub_vip = 8;
        state.settings.request_limits.paid_extra_slots = 2;
        state.settings.moderation.block_explicit = true;
        state.settings.moderation.blocked_artists = vec!["Artista Banido".to_string()];
        state.settings.paid.min_pix_brl = 10.0;
        state.settings.paid.min_bits = 250;
        state.settings.apple_music.playlist_name = "Live do Delte".to_string();
        store.save_persisted_state(&state).unwrap();

        let reopened = store.load_persisted_state();
        assert_eq!(reopened.settings.twitch.channel, "delte__");
        assert_eq!(reopened.settings.twitch.client_id_override, "customclient123456");
        assert_eq!(reopened.settings.request_limits.max_per_user, 4);
        assert_eq!(reopened.settings.request_limits.max_per_user_sub_vip, 8);
        assert_eq!(reopened.settings.request_limits.paid_extra_slots, 2);
        assert!(reopened.settings.moderation.block_explicit);
        assert_eq!(reopened.settings.moderation.blocked_artists, vec!["Artista Banido"]);
        assert_eq!(reopened.settings.paid.min_pix_brl, 10.0);
        assert_eq!(reopened.settings.paid.min_bits, 250);
        assert_eq!(reopened.settings.apple_music.playlist_name, "Live do Delte");
        assert!(!reopened.secrets.control_token.is_empty());
    }

    #[test]
    fn onedrive_sync_keeps_state_portable_and_credentials_per_pc() {
        let shared_onedrive_dir = std::env::temp_dir().join(format!(
            "project-stage-onedrive-{}",
            uuid::Uuid::new_v4()
        ));
        let pc_a_local = std::env::temp_dir().join(format!(
            "project-stage-pca-{}",
            uuid::Uuid::new_v4()
        ));
        let pc_b_local = std::env::temp_dir().join(format!(
            "project-stage-pcb-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&shared_onedrive_dir).unwrap();
        fs::create_dir_all(&pc_a_local).unwrap();
        fs::create_dir_all(&pc_b_local).unwrap();

        let make_pc = |local_dir: &Path| SettingsStore {
            state_file: shared_onedrive_dir.join("state.json"),
            credentials_file: local_dir.join("credentials.json"),
            runtime_log_file: shared_onedrive_dir.join("runtime.log"),
            diagnostics_dir: shared_onedrive_dir.clone(),
            storage: StorageInfo::default(),
            data_dir: shared_onedrive_dir.clone(),
            log_handle: Mutex::new(None),
        };

        let mut pc_a = make_pc(&pc_a_local);
        let mut state_a = configured_state();
        state_a.settings.twitch.channel = "delte__".to_string();
        state_a.settings.moderation.blocked_artists = vec!["Artista Sync".to_string()];
        state_a.secrets.pixgg_widget_url = "https://pixgg.com/alerts/pc-a-secret".to_string();
        state_a.secrets.control_token = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
        pc_a.save_persisted_state(&state_a).unwrap();

        // OneDrive state.json must NEVER contain secrets or DPAPI tokens.
        let raw_onedrive_state = fs::read_to_string(&pc_a.state_file).unwrap();
        assert!(!raw_onedrive_state.contains("pc-a-secret"));
        assert!(!raw_onedrive_state.contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(raw_onedrive_state.contains("Artista Sync"));

        // PC B opens the same OneDrive folder with its own local credentials:
        let mut pc_b = make_pc(&pc_b_local);
        let mut state_b = pc_b.load_persisted_state();
        assert_eq!(state_b.settings.twitch.channel, "delte__");
        assert_eq!(state_b.settings.moderation.blocked_artists, vec!["Artista Sync"]);
        assert!(pc_b.storage.warning.is_none());

        // PC B saves its own credentials + updates a setting -> PC A keeps its own credentials!
        state_b.secrets.pixgg_widget_url = "https://pixgg.com/alerts/pc-b-secret".to_string();
        state_b.settings.request_limits.max_per_user = 5;
        pc_b.save_persisted_state(&state_b).unwrap();

        let reloaded_a = pc_a.load_persisted_state();
        assert_eq!(reloaded_a.settings.request_limits.max_per_user, 5);
        assert_eq!(reloaded_a.secrets.pixgg_widget_url, "https://pixgg.com/alerts/pc-a-secret");
        assert_eq!(reloaded_a.secrets.control_token, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    }
}
