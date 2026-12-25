//! Centralized branding constants for the backend.
//! Change `APP_NAME` (and related identifiers) here when renaming the app.

pub const APP_NAME: &str = "Project Stage";
pub const APP_SLUG: &str = "project-stage";
pub const APP_EXE_NAME: &str = "ProjectStage.exe";
pub const STREAMER_DISPLAY: &str = "Delte";
pub const DEFAULT_CHANNEL: &str = "delte__";
pub const DEFAULT_STOREFRONT: &str = "br";
pub const DEFAULT_REQUEST_COMMAND: &str = "!sr";
pub const DEFAULT_PLAYLIST_NAME: &str = "Pedidos da Live";

/// Public Twitch Client ID (Device Code Flow, no client secret).
/// Users may still override this in Settings if they prefer their own Twitch app.
pub const DEFAULT_TWITCH_CLIENT_ID: &str = "iusqdinm6qcqk11tpyulcnvy6xu4o9";

/// Reference donation page shown as helper text in Settings.
/// The private PixGG alerts widget URL is NEVER stored in source code.
pub const PIXGG_DONATION_PAGE: &str = "https://pixgg.com/delte";

/// Fork and upstream repositories (GPL-3.0 attribution).
pub const FORK_REPO: &str = "Delte-Hub/project-stage";
pub const UPSTREAM_REPO_URL: &str = "https://github.com/kerdylives-beep/applecrap";
pub const FORK_RELEASES_API: &str =
    "https://api.github.com/repos/Delte-Hub/project-stage/releases/latest";
pub const USER_AGENT: &str = concat!("ProjectStage/", env!("CARGO_PKG_VERSION"));
