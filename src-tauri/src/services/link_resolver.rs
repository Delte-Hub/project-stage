//! Cross-platform music link resolution (Apple Music, Spotify, YouTube, YouTube Music).
//!
//! Security:
//! - Strict HTTPS + host whitelist (prevents SSRF against localhost/private IPs).
//! - Uses official oEmbed endpoints on fixed trusted hosts only.
//! - Cleans video-title noise (Official Video, Lyrics, Topic) before Apple Music search.

use reqwest::Client;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkKind {
    AppleMusic,
    Spotify,
    YouTube,
    YouTubeMusic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLink {
    pub kind: LinkKind,
    pub canonical_url: String,
    pub track_or_video_id: String,
}

/// Parses a supported music URL. Returns `None` for non-URLs or unsupported/unsafe hosts.
pub fn parse_supported_link(raw: &str) -> Option<ParsedLink> {
    let token = raw.trim().split_whitespace().next()?;
    let url = reqwest::Url::parse(token).ok()?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();

    if host == "music.apple.com" || host == "geo.music.apple.com" {
        let id = crate::services::queue_engine::extract_apple_music_track_id(token)?;
        return Some(ParsedLink {
            kind: LinkKind::AppleMusic,
            canonical_url: format!("https://music.apple.com{}", url.path()),
            track_or_video_id: id,
        });
    }

    if host == "open.spotify.com" {
        let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
        let track_pos = segments.iter().position(|s| *s == "track")?;
        let track_id = *segments.get(track_pos + 1)?;
        if is_alnum_id(track_id, 10, 40) {
            return Some(ParsedLink {
                kind: LinkKind::Spotify,
                canonical_url: format!("https://open.spotify.com/track/{track_id}"),
                track_or_video_id: track_id.to_string(),
            });
        }
        return None;
    }

    if host == "music.youtube.com" {
        let video_id = url
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned())?;
        if is_youtube_id(&video_id) {
            return Some(ParsedLink {
                kind: LinkKind::YouTubeMusic,
                canonical_url: format!("https://www.youtube.com/watch?v={video_id}"),
                track_or_video_id: video_id,
            });
        }
        return None;
    }

    if host == "youtube.com" || host == "www.youtube.com" || host == "m.youtube.com" {
        let video_id = url
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned())
            .or_else(|| {
                let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
                if matches!(segments.first().copied(), Some("shorts" | "embed" | "live")) {
                    segments.get(1).map(|s| (*s).to_string())
                } else {
                    None
                }
            })?;
        if is_youtube_id(&video_id) {
            return Some(ParsedLink {
                kind: LinkKind::YouTube,
                canonical_url: format!("https://www.youtube.com/watch?v={video_id}"),
                track_or_video_id: video_id,
            });
        }
        return None;
    }

    if host == "youtu.be" {
        let video_id = url.path_segments()?.find(|s| !s.is_empty())?.to_string();
        if is_youtube_id(&video_id) {
            return Some(ParsedLink {
                kind: LinkKind::YouTube,
                canonical_url: format!("https://www.youtube.com/watch?v={video_id}"),
                track_or_video_id: video_id,
            });
        }
        return None;
    }

    None
}

fn is_alnum_id(value: &str, min: usize, max: usize) -> bool {
    let len = value.len();
    len >= min && len <= max && value.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_youtube_id(value: &str) -> bool {
    let len = value.len();
    len >= 8
        && len <= 20
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Resolves a Spotify, YouTube, or YouTube Music link into a clean search query
/// ("Title Artist") for Apple Music catalog lookup.
pub async fn resolve_external_link_to_query(client: &Client, link: &ParsedLink) -> Option<String> {
    match link.kind {
        LinkKind::AppleMusic => None,
        LinkKind::Spotify => resolve_spotify_oembed(client, &link.canonical_url).await,
        LinkKind::YouTube | LinkKind::YouTubeMusic => {
            resolve_youtube_oembed(client, &link.canonical_url).await
        }
    }
}

async fn resolve_spotify_oembed(client: &Client, canonical_url: &str) -> Option<String> {
    let mut endpoint = reqwest::Url::parse("https://open.spotify.com/oembed").ok()?;
    endpoint
        .query_pairs_mut()
        .append_pair("url", canonical_url);
    let resp = client.get(endpoint).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let title = json.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
    if title.is_empty() {
        return None;
    }
    // Spotify oEmbed occasionally provides author_name; combine when distinct.
    let author = json
        .get("author_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if author.is_empty() || title.to_lowercase().contains(&author.to_lowercase()) {
        Some(clean_media_title(title))
    } else {
        Some(clean_media_title(&format!("{title} {author}")))
    }
}

async fn resolve_youtube_oembed(client: &Client, canonical_url: &str) -> Option<String> {
    let mut endpoint = reqwest::Url::parse("https://www.youtube.com/oembed").ok()?;
    endpoint
        .query_pairs_mut()
        .append_pair("url", canonical_url)
        .append_pair("format", "json");
    let resp = client.get(endpoint).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let raw_title = json.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
    if raw_title.is_empty() {
        return None;
    }
    let cleaned_title = clean_media_title(raw_title);
    let raw_author = json
        .get("author_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let cleaned_author = clean_youtube_author(raw_author);

    // If title already contains " - " (Artist - Song) or the author name, don't duplicate author.
    let title_has_separator = cleaned_title.contains(" - ") || cleaned_title.contains(" — ");
    let title_has_author = !cleaned_author.is_empty()
        && cleaned_title
            .to_lowercase()
            .contains(&cleaned_author.to_lowercase());

    if cleaned_author.is_empty() || title_has_separator || title_has_author {
        Some(cleaned_title)
    } else {
        Some(format!("{cleaned_title} {cleaned_author}"))
    }
}

pub fn clean_youtube_author(author: &str) -> String {
    let mut out = author.trim().to_string();
    for suffix in [" - Topic", " - tema", "VEVO", " Official", "Official"] {
        if let Some(stripped) = out.strip_suffix(suffix) {
            out = stripped.trim().to_string();
        }
    }
    out
}

/// Strips noisy YouTube/Spotify decorations like `(Official Music Video)`, `[Audio]`, `HD`, `MV`.
pub fn clean_media_title(title: &str) -> String {
    let mut cleaned = String::with_capacity(title.len());
    let mut depth_paren = 0_u32;
    let mut depth_bracket = 0_u32;
    let mut segment = String::new();

    for ch in title.chars() {
        match ch {
            '(' => {
                if depth_paren == 0 && depth_bracket == 0 {
                    segment.clear();
                } else {
                    segment.push(ch);
                }
                depth_paren += 1;
            }
            ')' if depth_paren > 0 => {
                depth_paren -= 1;
                if depth_paren == 0 && depth_bracket == 0 {
                    if !is_noise_tag(&segment) {
                        cleaned.push('(');
                        cleaned.push_str(&segment);
                        cleaned.push(')');
                    }
                    segment.clear();
                } else {
                    segment.push(ch);
                }
            }
            '[' => {
                if depth_paren == 0 && depth_bracket == 0 {
                    segment.clear();
                } else {
                    segment.push(ch);
                }
                depth_bracket += 1;
            }
            ']' if depth_bracket > 0 => {
                depth_bracket -= 1;
                if depth_paren == 0 && depth_bracket == 0 {
                    if !is_noise_tag(&segment) {
                        cleaned.push('[');
                        cleaned.push_str(&segment);
                        cleaned.push(']');
                    }
                    segment.clear();
                } else {
                    segment.push(ch);
                }
            }
            _ => {
                if depth_paren > 0 || depth_bracket > 0 {
                    segment.push(ch);
                } else {
                    cleaned.push(ch);
                }
            }
        }
    }

    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, '-' | '|' | '•'))
        .trim()
        .to_string()
}

fn is_noise_tag(segment: &str) -> bool {
    let lower = segment.to_lowercase();
    const NOISE: &[&str] = &[
        "official",
        "music video",
        "lyric",
        "audio",
        "visualizer",
        "clipe",
        "vídeo",
        "video oficial",
        "mv",
        "m/v",
        "4k",
        "hd",
        "hq",
        "remaster",
        "legendado",
        "tradução",
    ];
    NOISE.iter().any(|word| lower.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_music_links_and_blocks_ssrf_hosts() {
        let sp = parse_supported_link("https://open.spotify.com/track/3n3Ppam7vgaVa1iaRUc9Lp?si=xyz").unwrap();
        assert_eq!(sp.kind, LinkKind::Spotify);
        assert_eq!(sp.canonical_url, "https://open.spotify.com/track/3n3Ppam7vgaVa1iaRUc9Lp");

        let yt = parse_supported_link("https://youtu.be/dQw4w9WgXcQ?t=10").unwrap();
        assert_eq!(yt.kind, LinkKind::YouTube);
        assert_eq!(yt.track_or_video_id, "dQw4w9WgXcQ");

        let ytm = parse_supported_link("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD").unwrap();
        assert_eq!(ytm.kind, LinkKind::YouTubeMusic);

        // SSRF / arbitrary host guard
        assert!(parse_supported_link("http://127.0.0.1:4747/control/skip").is_none());
        assert!(parse_supported_link("http://169.254.169.254/latest/meta-data").is_none());
        assert!(parse_supported_link("https://evil.example/track/1234567890").is_none());
    }

    #[test]
    fn cleans_youtube_video_noise_preserving_feat() {
        assert_eq!(
            clean_media_title("aespa - Supernova (Official Music Video) [4K]"),
            "aespa - Supernova"
        );
        assert_eq!(
            clean_media_title("Song Name (feat. Guest) [Official Audio]"),
            "Song Name (feat. Guest)"
        );
        assert_eq!(clean_youtube_author("ILLIT - Topic"), "ILLIT");
    }
}
