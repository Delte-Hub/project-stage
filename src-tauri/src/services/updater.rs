use std::{fs, path::PathBuf};

use anyhow::{anyhow, Context, Result};
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;

use crate::models::UpdateInfo;

const RELEASES_LATEST_URL: &str = crate::branding::FORK_RELEASES_API;
const UPDATER_USER_AGENT: &str = crate::branding::USER_AGENT;

/// Public half of the ed25519 key that signs Project Stage releases.
/// Upstream AppleCrap signatures are rejected so an upstream release can
/// never overwrite Project Stage.
const RELEASE_PUBLIC_KEY: [u8; 32] = [
    0x63, 0x8e, 0xec, 0x56, 0x20, 0x63, 0xb6, 0x6a, 0xfe, 0xcc, 0xc5, 0xc9, 0x36, 0xa0, 0xfb, 0xc9,
    0x71, 0xe5, 0x94, 0xfc, 0xf1, 0x57, 0x99, 0x9d, 0x32, 0xf4, 0xfb, 0x45, 0xe5, 0xb5, 0x96, 0xf4,
];

#[derive(Deserialize)]
struct ReleasePayload {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

pub fn parse_version_tag(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches('v')).ok()
}

/// Ask GitHub for the latest release; Some(info) only when it is strictly
/// newer than the running version and carries a portable zip asset.
pub async fn check_latest(client: &reqwest::Client, current: &str) -> Result<Option<UpdateInfo>> {
    let current = parse_version_tag(current)
        .ok_or_else(|| anyhow!("The running version \"{current}\" is not valid semver."))?;

    let payload: ReleasePayload = client
        .get(RELEASES_LATEST_URL)
        .header("User-Agent", UPDATER_USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()
        .context("GitHub latest-release request failed")?
        .json()
        .await?;

    let Some(latest) = parse_version_tag(&payload.tag_name) else {
        return Ok(None);
    };
    if latest <= current {
        return Ok(None);
    }

    let Some(asset) = payload
        .assets
        .iter()
        .find(|asset| asset.name.to_lowercase().ends_with(".zip"))
    else {
        return Ok(None);
    };
    let signature = payload
        .assets
        .iter()
        .find(|candidate| candidate.name.eq_ignore_ascii_case(&format!("{}.sig", asset.name)));

    Ok(Some(UpdateInfo {
        version: payload.tag_name,
        release_url: payload.html_url,
        asset_url: asset.browser_download_url.clone(),
        signature_url: signature.map(|sig| sig.browser_download_url.clone()),
        rolled_back: false,
    }))
}

/// Download the release zip, verify its signature, and stage the new
/// executable next to the current one as "<name>.new". Nothing is extracted
/// from a zip that fails verification. Settings are untouched: the update
/// replaces only the exe, and all app data lives in ./data beside it.
pub async fn download_and_stage(client: &reqwest::Client, update: &UpdateInfo) -> Result<PathBuf> {
    let Some(signature_url) = update.signature_url.as_deref() else {
        anyhow::bail!("this release isn't signed, so it can't be installed automatically");
    };

    let signature = client
        .get(signature_url)
        .header("User-Agent", UPDATER_USER_AGENT)
        .send()
        .await?
        .error_for_status()
        .context("Update signature download failed")?
        .text()
        .await?;

    let bytes = client
        .get(&update.asset_url)
        .header("User-Agent", UPDATER_USER_AGENT)
        // A multi-megabyte download needs far longer than the shared
        // client's default, which is sized for small API calls.
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await?
        .error_for_status()
        .context("Update download failed")?
        .bytes()
        .await?;

    verify_release(&bytes, &signature)
        .context("the update failed its signature check and was not installed")?;

    let staged = tauri::async_runtime::spawn_blocking(move || -> Result<PathBuf> {
        let reader = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(reader).context("The update zip is unreadable")?;
        let exe_index = (0..archive.len())
            .find(|&index| {
                archive
                    .by_index(index)
                    .map(|entry| entry.name().to_lowercase().ends_with(".exe"))
                    .unwrap_or(false)
            })
            .ok_or_else(|| anyhow!("The update zip does not contain an executable."))?;

        let mut entry = archive.by_index(exe_index)?;
        let staged = crate::services::update_guard::Layout::current()?.staged();
        let mut output = fs::File::create(&staged)
            .with_context(|| format!("Cannot write next to the app at {}", staged.display()))?;
        std::io::copy(&mut entry, &mut output)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
        }
        Ok(staged)
    })
    .await??;

    Ok(staged)
}

/// Checks a release zip against its detached, base64-encoded ed25519
/// signature (produced by `scripts/pack-portable.mjs`).
fn verify_release(zip: &[u8], signature_b64: &str) -> Result<()> {
    if RELEASE_PUBLIC_KEY.iter().all(|&b| b == 0) {
        anyhow::bail!("auto-update signing key is not configured in this fork build");
    }
    let key = VerifyingKey::from_bytes(&RELEASE_PUBLIC_KEY)
        .map_err(|_| anyhow!("embedded release key is invalid"))?;
    verify_with_key(&key, zip, signature_b64)
}

fn verify_with_key(key: &VerifyingKey, data: &[u8], signature_b64: &str) -> Result<()> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(signature_b64.trim())
        .map_err(|_| anyhow!("signature is not valid base64"))?;
    let signature =
        Signature::from_slice(&raw).map_err(|_| anyhow!("signature has the wrong length"))?;
    key.verify_strict(data, &signature)
        .map_err(|_| anyhow!("signature does not match the release"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const SELFTEST_MESSAGE: &[u8] = b"project-stage-release-signing-selftest";

    #[test]
    fn configured_release_key_verifies_fork_and_rejects_upstream_signatures() {
        let fork_sig =
            "NRCSBnZttD8A6wNLo/qbFVuXX1TsYrXK2vGPf+PinEtScn8RLw5N74VaNmbCRrRO2NDPxYQcCFox60BNX5lLDA==";
        assert!(verify_release(SELFTEST_MESSAGE, fork_sig).is_ok());
        assert!(verify_release(b"tampered-payload", fork_sig).is_err());

        let upstream_sig =
            "IIy3FdysZcB0Oz2WZuox8naP1b4NPA0pr1ovOmyCK0pHx505jNeChRiKermWzCUN1cGP2rvuVzHYPq+4M3JqBQ==";
        assert!(verify_release(b"applecrap-release-signing-selftest", upstream_sig).is_err());
    }

    #[test]
    fn verify_with_key_round_trips_and_rejects_impostor() {
        let signer = SigningKey::from_bytes(&[9_u8; 32]);
        let sig = signer.sign(SELFTEST_MESSAGE);
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_bytes());
        assert!(verify_with_key(&signer.verifying_key(), SELFTEST_MESSAGE, &sig_b64).is_ok());

        let impostor = SigningKey::from_bytes(&[7_u8; 32]);
        assert!(verify_with_key(&impostor.verifying_key(), SELFTEST_MESSAGE, &sig_b64).is_err());
        assert!(verify_with_key(&signer.verifying_key(), b"tampered", &sig_b64).is_err());
    }

    #[test]
    fn garbage_signature_is_an_error() {
        let signer = SigningKey::from_bytes(&[9_u8; 32]);
        assert!(verify_with_key(&signer.verifying_key(), SELFTEST_MESSAGE, "not base64!!").is_err());
        assert!(verify_with_key(&signer.verifying_key(), SELFTEST_MESSAGE, "c2hvcnQ=").is_err());
    }

    #[test]
    fn parses_release_tags() {
        assert_eq!(
            parse_version_tag("v0.3.0-alpha.1"),
            Some(Version::parse("0.3.0-alpha.1").unwrap())
        );
        assert_eq!(
            parse_version_tag("1.2.3"),
            Some(Version::parse("1.2.3").unwrap())
        );
        assert_eq!(parse_version_tag("not-a-version"), None);
    }

    #[test]
    fn orders_prerelease_versions_correctly() {
        let alpha1 = parse_version_tag("v0.3.0-alpha.1").unwrap();
        let alpha2 = parse_version_tag("v0.3.0-alpha.2").unwrap();
        let stable = parse_version_tag("v0.3.0").unwrap();
        let next = parse_version_tag("v0.4.0-alpha.1").unwrap();

        assert!(alpha1 < alpha2);
        assert!(alpha2 < stable);
        assert!(stable < next);
    }
}
