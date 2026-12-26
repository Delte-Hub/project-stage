use anyhow::{Context, Result};
use reqwest::Client;
use scraper::{Html, Selector};
use serde::Deserialize;

use crate::{
    models::{AppleMusicSettings, TrackMatch},
    services::queue_engine::{
        extract_apple_music_track_id, is_url, normalize_text, strip_featuring, token_overlap,
        tokenize,
    },
};

const ITUNES_SEARCH_BASE: &str = "https://itunes.apple.com/search";
const ITUNES_LOOKUP_BASE: &str = "https://itunes.apple.com/lookup";

#[derive(Debug, Clone)]
pub enum CatalogSearchOutcome {
    /// Confident catalog match (or direct Apple Music link lookup).
    Confident(TrackMatch),
    /// Search was not confident (`is_confident == false`): do not guess;
    /// send to "Precisa de atenção" with up to 3 best options for one-click pick.
    Uncertain(Vec<TrackMatch>),
    /// No tracks found at all.
    NotFound,
}

#[derive(Clone)]
pub struct AppleCatalog {
    client: Client,
}

impl AppleCatalog {
    /// Takes the app's shared HTTP client, which carries the timeouts: a
    /// lookup with none could hang forever and stall request handling.
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    pub async fn search_top_track(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
    ) -> Result<Option<TrackMatch>> {
        self.search_top_track_with_policy(query, settings, false).await
    }

    pub async fn search_top_track_with_policy(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
        block_explicit: bool,
    ) -> Result<Option<TrackMatch>> {
        match self
            .resolve_request_with_policy(query, settings, block_explicit)
            .await?
        {
            CatalogSearchOutcome::Confident(track) => Ok(Some(track)),
            CatalogSearchOutcome::Uncertain(mut options) => Ok(options.drain(..).next()),
            CatalogSearchOutcome::NotFound => Ok(None),
        }
    }

    /// Resolves a viewer request into a confident match, up to 3 uncertain
    /// candidates (when `is_confident` is false), or `NotFound`.
    /// Direct Apple Music links always resolve directly to `Confident`.
    pub async fn resolve_request_with_policy(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
        block_explicit: bool,
    ) -> Result<CatalogSearchOutcome> {
        let mut effective_query = query.trim().to_string();
        let mut preferred_album: Option<String> = None;

        if let Some(link) = crate::services::link_resolver::parse_supported_link(&effective_query) {
            match link.kind {
                crate::services::link_resolver::LinkKind::AppleMusic => {
                    return Ok(
                        match self
                            .lookup_track_by_id(&link.track_or_video_id, settings)
                            .await?
                        {
                            Some(track) => CatalogSearchOutcome::Confident(track),
                            None => CatalogSearchOutcome::NotFound,
                        },
                    );
                }
                crate::services::link_resolver::LinkKind::Spotify
                | crate::services::link_resolver::LinkKind::YouTube
                | crate::services::link_resolver::LinkKind::YouTubeMusic => {
                    let Some(resolved) =
                        crate::services::link_resolver::resolve_external_link(&self.client, &link)
                            .await
                    else {
                        return Ok(CatalogSearchOutcome::NotFound);
                    };
                    effective_query = resolved.to_search_query();
                    preferred_album = resolved.album;
                }
            }
        } else if is_url(&effective_query) {
            let track_id = match extract_apple_music_track_id(&effective_query) {
                Some(track_id) => track_id,
                None => return Ok(CatalogSearchOutcome::NotFound),
            };
            return Ok(
                match self.lookup_track_by_id(&track_id, settings).await? {
                    Some(track) => CatalogSearchOutcome::Confident(track),
                    None => CatalogSearchOutcome::NotFound,
                },
            );
        }

        let results = self
            .search_tracks_with_policy_and_album(
                &effective_query,
                settings,
                block_explicit,
                preferred_album.as_deref(),
            )
            .await?;

        if results.is_empty() {
            return Ok(CatalogSearchOutcome::NotFound);
        }

        if is_confident(&effective_query, &results) {
            Ok(CatalogSearchOutcome::Confident(results.into_iter().next().unwrap()))
        } else {
            Ok(CatalogSearchOutcome::Uncertain(top_distinct_suggestions(
                results, 3,
            )))
        }
    }

    pub async fn lookup_track_by_id(
        &self,
        track_id: &str,
        settings: &AppleMusicSettings,
    ) -> Result<Option<TrackMatch>> {
        let mut url = reqwest::Url::parse(ITUNES_LOOKUP_BASE)?;
        url.query_pairs_mut()
            .append_pair("id", track_id)
            .append_pair("country", &settings.storefront.to_uppercase())
            .append_pair("entity", "song");

        let response = self.client.get(url).send().await?;
        let response = response
            .error_for_status()
            .context("iTunes Lookup API request failed")?;
        let payload: ItunesResponse = response.json().await?;

        Ok(payload
            .results
            .into_iter()
            .find(|song| {
                song.wrapper_type.as_deref() == Some("track")
                    && song.kind.as_deref() == Some("song")
            })
            .and_then(|song| song.into_track_match(&settings.storefront)))
    }

    pub async fn search_tracks(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
    ) -> Result<Vec<TrackMatch>> {
        self.search_tracks_with_policy(query, settings, false).await
    }

    pub async fn search_tracks_with_policy(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
        block_explicit: bool,
    ) -> Result<Vec<TrackMatch>> {
        self.search_tracks_with_policy_and_album(query, settings, block_explicit, None)
            .await
    }

    pub async fn search_tracks_with_policy_and_album(
        &self,
        query: &str,
        settings: &AppleMusicSettings,
        block_explicit: bool,
        preferred_album: Option<&str>,
    ) -> Result<Vec<TrackMatch>> {
        let search_term = clean_search_term(query);
        let mut matches = self
            .fetch_itunes_tracks(query, &search_term, settings, block_explicit, preferred_album)
            .await?;

        // If "nome da musica - nome do cantor" returned 0 hits on iTunes, retry searching
        // by song title alone while still scoring/ranking against both title & artist.
        if matches.is_empty() {
            if let Some((left, right)) = split_title_artist(query) {
                let mut fallback = self
                    .fetch_itunes_tracks(query, &left, settings, block_explicit, preferred_album)
                    .await
                    .unwrap_or_default();
                if fallback.is_empty() {
                    fallback = self
                        .fetch_itunes_tracks(
                            query,
                            &right,
                            settings,
                            block_explicit,
                            preferred_album,
                        )
                        .await
                        .unwrap_or_default();
                }
                matches = fallback;
            }
        }

        if matches.is_empty() {
            let mut web = self.fetch_web_search_tracks(query, &search_term, settings).await?;
            if let Some(first) = web.first_mut() {
                self.fill_in_details(first, settings).await;
            }
            if block_explicit {
                web.retain(|track| !track.explicit);
            }
            return Ok(web);
        }

        if !is_confident(query, &matches) {
            let web = self
                .fetch_web_search_tracks(query, &search_term, settings)
                .await
                .unwrap_or_default();
            if let Some(mut better) = pick_web_result(query, &matches[0], web) {
                self.fill_in_details(&mut better, settings).await;
                if !(block_explicit && better.explicit) {
                    matches.retain(|track| track.id != better.id);
                    matches.insert(0, better);
                }
            }
        }

        Ok(matches)
    }

    /// Site search results carry no album, artwork or length; the lookup
    /// API has them.
    async fn fill_in_details(&self, track: &mut TrackMatch, settings: &AppleMusicSettings) {
        if let Ok(Some(full)) = self.lookup_track_by_id(&track.id, settings).await {
            *track = full;
        }
    }

    async fn fetch_itunes_tracks(
        &self,
        original_query: &str,
        search_term: &str,
        settings: &AppleMusicSettings,
        block_explicit: bool,
        preferred_album: Option<&str>,
    ) -> Result<Vec<TrackMatch>> {
        let mut url = reqwest::Url::parse(ITUNES_SEARCH_BASE)?;
        url.query_pairs_mut()
            .append_pair("term", search_term)
            .append_pair("country", &settings.storefront.to_uppercase())
            .append_pair("media", "music")
            .append_pair("entity", "song")
            .append_pair("limit", "25")
            .append_pair("explicit", if block_explicit { "No" } else { "Yes" });

        let response = self.client.get(url).send().await?;
        let response = response
            .error_for_status()
            .context("iTunes Search API request failed")?;
        let payload: ItunesResponse = response.json().await?;

        let mut matches = payload
            .results
            .into_iter()
            .filter(|song| {
                song.wrapper_type.as_deref() == Some("track")
                    && song.kind.as_deref() == Some("song")
            })
            .filter(|song| {
                if block_explicit {
                    !song
                        .track_explicitness
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case("explicit"))
                } else {
                    true
                }
            })
            .filter_map(|song| {
                let score = score_track_with_album(original_query, &song, preferred_album);
                song.into_track_match(&settings.storefront)
                    .map(|track| (track, score))
            })
            .collect::<Vec<_>>();

        matches.sort_by(|left, right| right.1.cmp(&left.1));
        Ok(matches.into_iter().map(|(track, _)| track).collect())
    }

    async fn fetch_web_search_tracks(
        &self,
        original_query: &str,
        search_term: &str,
        settings: &AppleMusicSettings,
    ) -> Result<Vec<TrackMatch>> {
        let search_url = Self::build_search_url(search_term, &settings.storefront);
        let response = self.client.get(&search_url).send().await?;
        let response = response
            .error_for_status()
            .context("Apple Music web search request failed")?;
        let html = response.text().await?;
        let document = Html::parse_document(&html);
        // Accept any locale (English "Song", Portuguese "Música"/"Canção", etc.);
        // `parse_song_aria_label` filters to actual song cards.
        let song_selector =
            Selector::parse("[data-testid='top-search-result'][aria-label]")
                .expect("valid selector");
        // Song results link to the album with `?i=`; newer pages may link to
        // `/song/` instead, so accept both.
        let link_selector = Selector::parse(
            "a.click-action[href*='/album/'][href*='?i='], a.click-action[href*='/song/']",
        )
        .expect("valid selector");

        let mut matches = Vec::new();
        for element in document.select(&song_selector) {
            let Some(label) = element.value().attr("aria-label") else {
                continue;
            };
            let Some(link) = element
                .select(&link_selector)
                .next()
                .and_then(|anchor| anchor.value().attr("href"))
            else {
                continue;
            };

            let Some((title, artist)) = parse_song_aria_label(label) else {
                continue;
            };
            let Ok(url) = normalize_apple_music_link(link) else {
                continue;
            };
            let Some(track_id) = extract_apple_music_track_id(&url) else {
                continue;
            };

            matches.push(TrackMatch {
                id: track_id,
                title,
                artist_name: artist,
                album_name: String::new(),
                duration_ms: None,
                url,
                artwork_url: None,
                explicit: false,
                is_cleaned: false,
            });
        }

        if matches.is_empty() {
            return Ok(matches);
        }

        rank_web_tracks(original_query, &mut matches);
        Ok(matches)
    }

    pub fn build_search_url(query: &str, storefront: &str) -> String {
        let mut url = reqwest::Url::parse(&format!(
            "https://music.apple.com/{}/search",
            if storefront.trim().is_empty() {
                "us"
            } else {
                storefront
            }
        ))
        .expect("valid Apple Music search url");
        url.query_pairs_mut()
            .append_pair("term", query)
            .append_pair("app", "music");
        url.to_string()
    }
}

fn normalize_apple_music_link(link: &str) -> Result<String> {
    let base = reqwest::Url::parse("https://music.apple.com")?;
    let parsed = base.join(link)?;
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if parsed.scheme() != "https" || host != "music.apple.com" {
        anyhow::bail!("Apple Music search returned an unexpected link host.");
    }
    Ok(parsed.to_string())
}

#[derive(Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ItunesResponse {
    results: Vec<ItunesSong>,
}

#[derive(Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ItunesSong {
    wrapper_type: Option<String>,
    kind: Option<String>,
    track_id: Option<u64>,
    collection_id: Option<u64>,
    track_name: Option<String>,
    artist_name: Option<String>,
    collection_name: Option<String>,
    track_time_millis: Option<i64>,
    artwork_url100: Option<String>,
    primary_genre_name: Option<String>,
    track_explicitness: Option<String>,
}

impl ItunesSong {
    fn into_track_match(self, storefront: &str) -> Option<TrackMatch> {
        let track_id = self.track_id?;
        let collection_id = self.collection_id?;
        let title = self
            .track_name
            .unwrap_or_else(|| "Unknown title".to_string());
        let artist = self
            .artist_name
            .unwrap_or_else(|| "Unknown artist".to_string());
        let album = self.collection_name.unwrap_or_default();
        let explicit = self
            .track_explicitness
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case("explicit"));
        let is_cleaned = self
            .track_explicitness
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case("cleaned"));

        Some(TrackMatch {
            id: track_id.to_string(),
            title: title.clone(),
            artist_name: artist.clone(),
            album_name: album.clone(),
            duration_ms: self.track_time_millis,
            url: build_track_url(track_id, collection_id, &title, &album, storefront),
            artwork_url: self.artwork_url100,
            explicit,
            is_cleaned,
        })
    }
}

fn build_track_url(
    track_id: u64,
    collection_id: u64,
    title: &str,
    album: &str,
    storefront: &str,
) -> String {
    let storefront = if storefront.trim().is_empty() {
        crate::branding::DEFAULT_STOREFRONT
    } else {
        storefront
    };
    let slug = slugify(if album.trim().is_empty() {
        title
    } else {
        album
    });
    format!(
        "https://music.apple.com/{}/album/{}/{collection_id}?i={track_id}&app=music",
        storefront.to_lowercase(),
        slug
    )
}

fn slugify(value: &str) -> String {
    let normalized = normalize_text(value);
    if normalized.is_empty() {
        "track".to_string()
    } else {
        normalized.replace(' ', "-")
    }
}

/// Markers that identify karaoke/cover/tribute/troll recordings.
const IMITATION_MARKERS: &[&str] = &[
    "karaoke",
    "originally performed",
    "in the style of",
    "as made famous",
    "made famous by",
    "tribute to",
    "tribute band",
    "cover version",
    "instrumental version",
    "backing track",
    "lullaby",
    "rockabye",
    "kidz bop",
    "music box version",
    "8 bit",
    "sped up",
    "slowed",
    "nightcore",
    "8d audio",
    "piano version",
    "acoustic cover",
    "chipmunk",
];

fn imitation_penalty(query_normalized: &str, title: &str, artist: &str, album: &str) -> i32 {
    let query_wants_imitation = IMITATION_MARKERS
        .iter()
        .any(|marker| query_normalized.contains(marker))
        || query_normalized.contains("cover")
        || query_normalized.contains("instrumental");
    if query_wants_imitation {
        return 0;
    }

    let is_imitation = IMITATION_MARKERS
        .iter()
        .any(|marker| title.contains(marker) || artist.contains(marker) || album.contains(marker));
    if is_imitation {
        -600
    } else {
        0
    }
}

/// Words that mark a cover wherever they appear as a whole word (unlike
/// "cover" inside "Undercover").
const COVER_WORDS: &[&str] = &["cover", "covers", "tribute"];

fn is_cover(title: &str, artist: &str, album: &str) -> bool {
    [title, artist, album].iter().any(|field| {
        field
            .split_whitespace()
            .any(|word| COVER_WORDS.contains(&word))
    })
}

/// The artists in a credit, each normalized: "Sullivan King, T-Pain &
/// Zoey808" gives ["sullivan king", "t pain", "zoey808"]. The whole credit
/// is included too, for acts whose name contains "&" or "and".
fn credited_artists(artist: &str) -> Vec<String> {
    let mut names = vec![normalize_text(artist)];
    let lowered = format!(" {} ", artist.to_lowercase());
    let mut split = lowered.clone();
    for separator in [",", "&", "+", " and ", " x ", " with ", " feat. ", " feat ", " featuring ", " ft. ", " ft "] {
        split = split.replace(separator, "|");
    }
    for part in split.split('|') {
        let name = normalize_text(part);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names.retain(|name| !name.is_empty());
    names
}

/// Whether `name` (normalized) appears in the query as whole words, with or
/// without its spaces: "tpain" and "t pain" both name "t pain".
fn name_in_query(query_tokens: &[&str], name: &str) -> bool {
    let name_tokens = name.split_whitespace().collect::<Vec<_>>();
    if name_tokens.is_empty() {
        return false;
    }
    if query_tokens.windows(name_tokens.len()).any(|window| window == name_tokens.as_slice()) {
        return true;
    }
    // Compacted or split spellings ("tpain" for "t pain", "t pain" for
    // "tpain"), only for names long enough not to match by chance.
    let compact = name_tokens.concat();
    if compact.len() < 4 {
        return false;
    }
    (1..=name_tokens.len().max(3)).any(|width| {
        query_tokens
            .windows(width)
            .any(|window| window.concat() == compact)
    })
}

/// The credited artists the request names ("redbone childish gambino"
/// names Childish Gambino; "tpain push up" names T-Pain in "Sullivan King,
/// T-Pain & Zoey808").
fn named_artists(query: &str, artist: &str) -> Vec<String> {
    let query = strip_featuring(&normalize_text(query));
    let query_tokens = query.split_whitespace().collect::<Vec<_>>();
    credited_artists(artist)
        .into_iter()
        .filter(|name| name_in_query(&query_tokens, name))
        .collect()
}

/// Whether the request names this artist, or any one artist in its credit.
fn artist_named_in(query: &str, artist: &str) -> bool {
    !named_artists(query, artist).is_empty()
}

/// Words a request can carry that are never part of what it asks for.
const FILLER_WORDS: &[&str] = &["by", "song", "please", "pls", "plz"];

/// Whether the track's title holds every word of the request that isn't
/// one of its credited artists ("push up" isn't covered by "Up").
fn title_covers_request(query: &str, track: &TrackMatch) -> bool {
    let query = strip_featuring(&normalize_text(query));
    let mut artist_words = std::collections::HashSet::new();
    for name in named_artists(&query, &track.artist_name) {
        artist_words.extend(name.split_whitespace().map(str::to_string));
        artist_words.insert(name.replace(' ', ""));
    }
    let title = strip_featuring(&normalize_text(&track.title));
    let title_words = tokenize(&title);
    // "dont" is in "Don't" once the spaces are gone.
    let title_compact = title.replace(' ', "");
    query
        .split_whitespace()
        .filter(|word| !artist_words.contains(*word) && !FILLER_WORDS.contains(word))
        .all(|word| title_words.contains(word) || title_compact.contains(word))
}

/// False when the best pick looks wrong for the request:
/// - another candidate is by an artist the request names but the pick isn't;
/// - the pick's title is missing words the request asked for (e.g. wrong artist);
/// - the request named no artist at all and multiple distinct artists compete
///   with a matching title (ambiguous common song name like "Stay").
fn is_confident(query: &str, ranked: &[TrackMatch]) -> bool {
    let Some(best) = ranked.first() else {
        return false;
    };
    let named = ranked
        .iter()
        .any(|track| artist_named_in(query, &track.artist_name));
    if !named {
        let best_artist = normalize_text(&best.artist_name);
        let best_title = strip_featuring(&normalize_text(&best.title));
        let competing_artist = ranked.iter().skip(1).any(|other| {
            let other_artist = normalize_text(&other.artist_name);
            let other_title = strip_featuring(&normalize_text(&other.title));
            !other_artist.is_empty()
                && other_artist != best_artist
                && (other_title == best_title || title_covers_request(query, other))
        });
        if competing_artist {
            return false;
        }
    }
    let right_artist = !named || artist_named_in(query, &best.artist_name);
    right_artist && title_covers_request(query, best)
}

/// Returns up to `limit` distinct candidate tracks (deduplicated by normalized
/// title + artist) to show in "Precisa de atenção".
fn top_distinct_suggestions(tracks: Vec<TrackMatch>, limit: usize) -> Vec<TrackMatch> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(limit);
    for track in tracks {
        let key = format!(
            "{}|{}",
            strip_featuring(&normalize_text(&track.title)),
            normalize_text(&track.artist_name)
        );
        if seen.insert(key) {
            out.push(track);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// The site search result to use instead of the search API's best pick:
/// its top result, when that scores higher than the pick by the same
/// measure. A tie keeps the pick.
fn pick_web_result(query: &str, best: &TrackMatch, web: Vec<TrackMatch>) -> Option<TrackMatch> {
    let best_score = score_web_track(query, best);
    web.into_iter()
        .next()
        .filter(|top| top.id != best.id && score_web_track(query, top) > best_score)
}

#[cfg(test)]
fn score_track(query: &str, song: &ItunesSong) -> i32 {
    score_track_with_album(query, song, None)
}

fn score_track_with_album(query: &str, song: &ItunesSong, preferred_album: Option<&str>) -> i32 {
    let query_normalized = strip_featuring(&normalize_text(query));
    let title = strip_featuring(&normalize_text(
        song.track_name.as_deref().unwrap_or_default(),
    ));
    let artist = normalize_text(song.artist_name.as_deref().unwrap_or_default());
    let album = normalize_text(song.collection_name.as_deref().unwrap_or_default());
    let mut score = imitation_penalty(&query_normalized, &title, &artist, &album);
    let wants_cover = COVER_WORDS
        .iter()
        .any(|word| query_normalized.split_whitespace().any(|token| token == *word));
    if score == 0 && !wants_cover && is_cover(&title, &artist, &album) {
        score -= 600;
    }

    // Always prefer the explicit version over a cleaned/radio-edit version when both exist.
    match song.track_explicitness.as_deref() {
        Some(value) if value.eq_ignore_ascii_case("explicit") => score += 140,
        Some(value) if value.eq_ignore_ascii_case("cleaned") => score -= 120,
        _ => {}
    }

    if title == query_normalized {
        // A title that swallows the entire query while the artist shares no
        // words with it is usually a cover named after the request.
        score += if artist.is_empty() || token_overlap(&artist, &query_normalized) > 0.0 {
            300
        } else {
            60
        };
    }
    if format!("{artist} {title}") == query_normalized
        || format!("{title} {artist}") == query_normalized
    {
        score += 240;
    }
    if artist == query_normalized {
        score += 50;
    }
    if !title.is_empty() && query_normalized.contains(&title) {
        score += 120;
    }
    if !query_normalized.is_empty() && title.contains(&query_normalized) {
        score += 80;
    }
    if !artist.is_empty() && query_normalized.contains(&artist) {
        score += 70;
    } else if artist_named_in(&query_normalized, song.artist_name.as_deref().unwrap_or_default()) {
        score += 60;
    }
    if !query_normalized.is_empty() && artist.contains(&query_normalized) {
        score += 30;
    }
    if !album.is_empty() && query_normalized.contains(&album) {
        score += 15;
    }

    for term in query_normalized.split_whitespace() {
        if title.contains(term) {
            score += 18;
        }
        if artist.contains(term) {
            score += 10;
        }
        if album.contains(term) {
            score += 4;
        }
    }

    score += (token_overlap(&title, &query_normalized) * 160.0).round() as i32;
    score += (token_overlap(&artist, &query_normalized) * 90.0).round() as i32;

    if !query_normalized.contains("live")
        && !query_normalized.contains("edit")
        && !query_normalized.contains("remix")
        && !query_normalized.contains("version")
        && !query_normalized.contains("karaoke")
        && (title.contains("live")
            || title.contains("edit")
            || title.contains("remix")
            || title.contains("version")
            || title.contains("karaoke"))
    {
        score -= 40;
    }

    if !query_normalized.contains("soundtrack")
        && !query_normalized.contains("from ")
        && (album.contains("soundtrack") || album.contains("from "))
    {
        score -= 8;
    }

    if song.primary_genre_name.as_deref() == Some("Hip-Hop/Rap") {
        score += 2;
    }

    // Structured bonus when the viewer writes "nome da musica - nome do cantor" (or "cantor - musica").
    if let Some((left, right)) = split_title_artist(query) {
        let left_norm = strip_featuring(&normalize_text(&left));
        let right_norm = normalize_text(&right);
        let raw_artist = song.artist_name.as_deref().unwrap_or_default();

        let title_matches_left = !left_norm.is_empty()
            && (title == left_norm
                || title.contains(&left_norm)
                || token_overlap(&title, &left_norm) >= 0.6);
        let artist_matches_right = !right_norm.is_empty()
            && (artist == right_norm
                || artist.contains(&right_norm)
                || right_norm.contains(&artist)
                || artist_named_in(&right_norm, raw_artist)
                || token_overlap(&artist, &right_norm) >= 0.5);

        let title_matches_right = !right_norm.is_empty()
            && (title == right_norm
                || title.contains(&right_norm)
                || token_overlap(&title, &right_norm) >= 0.6);
        let artist_matches_left = !left_norm.is_empty()
            && (artist == left_norm
                || artist.contains(&left_norm)
                || left_norm.contains(&artist)
                || artist_named_in(&left_norm, raw_artist)
                || token_overlap(&artist, &left_norm) >= 0.5);

        if title_matches_left && artist_matches_right {
            score += 320;
        } else if title_matches_right && artist_matches_left {
            score += 260;
        }
    }

    // Album preference bonus (e.g. from Spotify og:description "Artist · Album · Song · Year").
    if let Some(target_album) = preferred_album.map(normalize_text).filter(|a| !a.is_empty()) {
        if !album.is_empty() {
            if album == target_album {
                score += 220;
            } else if album.contains(&target_album)
                || target_album.contains(&album)
                || token_overlap(&album, &target_album) >= 0.6
            {
                score += 120;
            }
        }
    }

    score
}

/// Splits queries written as "nome da musica - nome do cantor" (supporting `-`, `–`, `—`).
fn split_title_artist(query: &str) -> Option<(String, String)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = query.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                return Some((l.to_string(), r.to_string()));
            }
        }
    }
    None
}

/// Removes ` - ` / ` – ` / ` — ` separators before sending the term to iTunes Search API.
fn clean_search_term(query: &str) -> String {
    if let Some((left, right)) = split_title_artist(query) {
        format!("{left} {right}")
    } else {
        query.trim().to_string()
    }
}

/// Best site search result first, duplicates dropped.
fn rank_web_tracks(query: &str, matches: &mut Vec<TrackMatch>) {
    matches.sort_by(|left, right| {
        score_web_track(query, right)
            .cmp(&score_web_track(query, left))
            .then_with(|| left.title.cmp(&right.title))
    });
    matches.dedup_by(|left, right| left.id == right.id || left.url == right.url);
}

fn score_web_track(query: &str, track: &TrackMatch) -> i32 {
    let query_normalized = strip_featuring(&normalize_text(query));
    let title = strip_featuring(&normalize_text(&track.title));
    let artist = normalize_text(&track.artist_name);
    let mut score = imitation_penalty(&query_normalized, &title, &artist, "");

    if title == query_normalized {
        score += 300;
    }
    if format!("{artist} {title}") == query_normalized
        || format!("{title} {artist}") == query_normalized
    {
        score += 240;
    }
    if !title.is_empty() && query_normalized.contains(&title) {
        score += 120;
    }
    if !artist.is_empty() && query_normalized.contains(&artist) {
        score += 70;
    } else if artist_named_in(&query_normalized, &track.artist_name) {
        score += 60;
    }
    score += (token_overlap(&title, &query_normalized) * 160.0).round() as i32;
    score += (token_overlap(&artist, &query_normalized) * 90.0).round() as i32;
    score
}

fn parse_song_aria_label(value: &str) -> Option<(String, String)> {
    let normalized = value
        .replace('\u{00A0}', " ")
        .replace('\u{2004}', " ")
        .replace('\u{2014}', " ")
        .replace('\u{00B7}', "|");
    let parts = normalized
        .split('|')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();

    if parts.len() < 3 {
        return None;
    }
    let kind = normalize_text(parts[1]);
    if !matches!(kind.as_str(), "song" | "musica" | "cancao") {
        return None;
    }

    Some((parts[0].to_string(), parts[2].to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn itunes(title: &str, artist: &str, album: &str) -> ItunesSong {
        ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some(title.to_string()),
            artist_name: Some(artist.to_string()),
            collection_name: Some(album.to_string()),
            ..Default::default()
        }
    }

    fn matched(id: &str, title: &str, artist: &str) -> TrackMatch {
        TrackMatch {
            id: id.to_string(),
            title: title.to_string(),
            artist_name: artist.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn covers_named_in_the_album_are_marked_down() {
        let query = "redbone childish gambino";
        let cover = itunes("Redbone", "Smooth Jazz All Stars", "Smooth Jazz All Stars Cover Childish Gambino");
        let piano = itunes("Redbone (Piano Arrangement)", "The Theorist", "Piano Covers, Vol. 8");
        let real = itunes("Redbone", "Childish Gambino", "\"Awaken, My Love!\"");
        assert!(score_track(query, &cover) < 0);
        assert!(score_track(query, &piano) < 0);
        assert!(score_track(query, &real) > 300);
        // Asking for a cover still finds one.
        assert!(score_track("redbone smooth jazz cover", &cover) > 0);
        // "Cover" inside a word isn't a cover.
        assert!(!is_cover("undercover", "kid cudi", "man on the moon"));
    }

    #[test]
    fn a_named_artist_that_isnt_the_pick_triggers_a_second_look() {
        let query = "Redbone Childish Gambino";
        let ranked = vec![
            matched("1", "Redbone", "Lofi Fruits Music"),
            matched("2", "Me and Your Mama", "Childish Gambino"),
        ];
        assert!(!is_confident(query, &ranked));

        let good = vec![matched("3", "Redbone", "Childish Gambino")];
        assert!(is_confident(query, &good));

        // No artist named: nothing to check against.
        assert!(is_confident("redbone", &[matched("1", "Redbone", "Lofi Fruits Music")]));
        // Artists match on whole words only.
        assert!(!artist_named_in("human nature michael jackson", "Jackson 5"));
    }

    // Regression tests from a real chat log (2026-10-04): "Push Up" by
    // Sullivan King, T-Pain & Zoey808 (catalog id 6774717255). The search
    // API didn't return it for these requests; the site search lists it
    // first.
    fn push_up() -> TrackMatch {
        matched("6774717255", "Push Up", "Sullivan King, T-Pain & Zoey808")
    }

    fn site_results(query: &str) -> Vec<TrackMatch> {
        let mut web = vec![
            matched("1", "Up", "Cardi B"),
            push_up(),
            matched("2", "BLOODBATH (feat. Sullivan King)", "Excision"),
        ];
        rank_web_tracks(query, &mut web);
        web
    }

    #[test]
    fn splits_multi_artist_credits() {
        assert_eq!(
            credited_artists("Sullivan King, T-Pain & Zoey808"),
            vec!["sullivan king t pain zoey808", "sullivan king", "t pain", "zoey808"]
        );
        assert!(credited_artists("Lil Nas X").contains(&"lil nas x".to_string()));
        assert!(credited_artists("Daft Punk feat. Pharrell Williams").contains(&"pharrell williams".to_string()));
    }

    #[test]
    fn any_credited_artist_counts_as_named_in_any_spelling() {
        let credit = "Sullivan King, T-Pain & Zoey808";
        assert!(artist_named_in("tpain push up", credit));
        assert!(artist_named_in("T-Pain Push Up", credit));
        assert!(artist_named_in("push up sullivan king", credit));
        assert!(artist_named_in("push up sullivan king t-pain zoey808", credit));
        assert!(!artist_named_in("push up", credit));
        // A split spelling of a one-word name.
        assert!(artist_named_in("t pain buy u a drank", "TPain"));
        // Still whole words only.
        assert!(!artist_named_in("human nature michael jackson", "Jackson 5"));
        assert!(!artist_named_in("upside down", "Sullivan King, T-Pain & Zoey808"));
    }

    #[test]
    fn wrong_picks_for_push_up_trigger_a_second_look() {
        // What each request queued in 0.8.0.
        for (query, wrong) in [
            ("tpain push up", matched("1", "Up", "Cardi B")),
            ("T-Pain Push Up", matched("1", "Up", "Cardi B")),
            ("push up sullivan king", matched("2", "BLOODBATH (feat. Sullivan King)", "Excision")),
            ("push up sullivan king", matched("3", "BLOODBATH", "Excision & Sullivan King")),
        ] {
            assert!(!is_confident(query, &[wrong]), "{query}");
        }
        // The full credit already worked, and the right pick stays put.
        assert!(is_confident("push up sullivan king t-pain zoey808", &[push_up()]));
        assert!(is_confident("tpain push up", &[push_up()]));
        assert!(is_confident("push up by sullivan king", &[push_up()]));
        assert!(is_confident("dont stop me now queen", &[matched("4", "Don't Stop Me Now", "Queen")]));
    }

    #[test]
    fn site_search_result_replaces_a_worse_pick() {
        for (query, wrong) in [
            ("tpain push up", matched("1", "Up", "Cardi B")),
            ("T-Pain Push Up", matched("1", "Up", "Cardi B")),
            ("push up sullivan king", matched("2", "BLOODBATH (feat. Sullivan King)", "Excision")),
        ] {
            let pick = pick_web_result(query, &wrong, site_results(query));
            assert_eq!(pick.map(|track| track.id).as_deref(), Some("6774717255"), "{query}");
        }
    }

    #[test]
    fn site_search_never_replaces_an_equal_or_better_pick() {
        let query = "human nature michael jackson thriller";
        let best = matched("10", "Human Nature", "Michael Jackson");
        assert!(!is_confident(query, &[best.clone()]));
        let mut web = vec![
            matched("11", "Thriller", "Michael Jackson"),
            best.clone(),
        ];
        rank_web_tracks(query, &mut web);
        assert!(pick_web_result(query, &best, web).is_none());
        // The pick itself at the top of the site search changes nothing.
        assert!(pick_web_result("tpain push up", &push_up(), vec![push_up()]).is_none());
    }

    #[test]
    fn score_prefers_exact_title_artist() {
        let song = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Human Nature".to_string()),
            artist_name: Some("Michael Jackson".to_string()),
            collection_name: Some("Thriller".to_string()),
            ..Default::default()
        };

        assert!(score_track("human nature michael jackson", &song) > 200);
    }

    #[test]
    fn real_track_outranks_karaoke_named_after_query() {
        let real = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Human Nature".to_string()),
            artist_name: Some("Michael Jackson".to_string()),
            collection_name: Some("Thriller".to_string()),
            ..Default::default()
        };
        let karaoke_exact_title = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Human Nature Michael Jackson".to_string()),
            artist_name: Some("Party Tyme Karaoke".to_string()),
            collection_name: Some("Karaoke Super Hits".to_string()),
            ..Default::default()
        };
        let karaoke_styled = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some(
                "Human Nature (Originally Performed by Michael Jackson) [Karaoke Version]"
                    .to_string(),
            ),
            artist_name: Some("Karaoke Cloud".to_string()),
            collection_name: Some("Karaoke Hits".to_string()),
            ..Default::default()
        };

        let query = "human nature michael jackson";
        assert!(score_track(query, &real) > score_track(query, &karaoke_exact_title));
        assert!(score_track(query, &real) > score_track(query, &karaoke_styled));
    }

    #[test]
    fn featured_artist_title_outranks_lullaby_cover() {
        // Real-world failure: "Uptown Funk Bruno Mars" matched the Rockabye
        // Baby! lullaby because the real track credits Mark Ronson with Bruno
        // Mars only in the title's feat clause.
        let real = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Uptown Funk (feat. Bruno Mars)".to_string()),
            artist_name: Some("Mark Ronson".to_string()),
            collection_name: Some("Uptown Special".to_string()),
            ..Default::default()
        };
        let lullaby = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Uptown Funk".to_string()),
            artist_name: Some("Rockabye Baby!".to_string()),
            collection_name: Some("Lullaby Renditions of Bruno Mars".to_string()),
            ..Default::default()
        };

        let query = "uptown funk bruno mars";
        assert!(score_track(query, &real) > score_track(query, &lullaby));
    }

    #[test]
    fn karaoke_request_still_finds_karaoke() {
        let karaoke = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("Human Nature (Karaoke Version)".to_string()),
            artist_name: Some("Karaoke Cloud".to_string()),
            collection_name: Some("Karaoke Hits".to_string()),
            ..Default::default()
        };

        assert!(score_track("human nature karaoke", &karaoke) > 0);
    }

    #[test]
    fn builds_search_url() {
        let url = AppleCatalog::build_search_url("human nature", "us");
        assert!(url.contains("music.apple.com/us/search"));
    }

    #[test]
    fn normalizes_relative_apple_music_links() {
        let url = normalize_apple_music_link("/us/album/example/1?i=2").unwrap();
        assert_eq!(url, "https://music.apple.com/us/album/example/1?i=2");
    }

    #[test]
    fn parses_song_aria_label() {
        let parsed = parse_song_aria_label(
            "Overqualified\u{2004}\u{00B7}\u{2004}Song\u{2004}\u{00B7}\u{2004}Durand Bernarr",
        );
        assert_eq!(
            parsed,
            Some(("Overqualified".to_string(), "Durand Bernarr".to_string()))
        );
    }

    #[test]
    fn prefers_explicit_over_cleaned_version_when_both_exist() {
        let cleaned = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("HUMBLE.".to_string()),
            artist_name: Some("Kendrick Lamar".to_string()),
            collection_name: Some("DAMN.".to_string()),
            track_explicitness: Some("cleaned".to_string()),
            ..Default::default()
        };
        let explicit = ItunesSong {
            wrapper_type: Some("track".to_string()),
            kind: Some("song".to_string()),
            track_name: Some("HUMBLE.".to_string()),
            artist_name: Some("Kendrick Lamar".to_string()),
            collection_name: Some("DAMN.".to_string()),
            track_explicitness: Some("explicit".to_string()),
            ..Default::default()
        };

        let query = "humble kendrick lamar";
        assert!(score_track(query, &explicit) > score_track(query, &cleaned));
    }

    #[test]
    fn parses_portuguese_song_aria_label() {
        let parsed = parse_song_aria_label(
            "Evidências\u{2004}\u{00B7}\u{2004}Música\u{2004}\u{00B7}\u{2004}Chitãozinho & Xororó",
        );
        assert_eq!(
            parsed,
            Some((
                "Evidências".to_string(),
                "Chitãozinho & Xororó".to_string()
            ))
        );
    }

    #[test]
    fn parses_and_scores_title_dash_artist_format() {
        assert_eq!(
            split_title_artist("Evidências - Chitãozinho & Xororó"),
            Some((
                "Evidências".to_string(),
                "Chitãozinho & Xororó".to_string()
            ))
        );
        assert_eq!(
            clean_search_term("Starboy – The Weeknd"),
            "Starboy The Weeknd"
        );

        let right_singer = itunes("Evidências", "Chitãozinho & Xororó", "Cowboy do Asfalto");
        let wrong_singer = itunes("Evidências", "Outro Cantor", "Covers");
        let query = "Evidências - Chitãozinho & Xororó";
        assert!(score_track(query, &right_singer) > score_track(query, &wrong_singer) + 300);
    }

    #[test]
    fn uncertain_sr_without_artist_or_with_wrong_artist_is_not_confident_and_yields_top_3() {
        // 1) Common song title without artist: multiple distinct artists compete -> NOT confident.
        let stay_candidates = vec![
            matched("1", "Stay", "The Kid LAROI & Justin Bieber"),
            matched("2", "Stay", "Rihanna"),
            matched("3", "Stay", "Zedd & Alessia Cara"),
            matched("4", "Stay", "Post Malone"),
        ];
        assert!(!is_confident("Stay", &stay_candidates));
        let top3 = top_distinct_suggestions(stay_candidates, 3);
        assert_eq!(top3.len(), 3);
        assert_eq!(top3[0].artist_name, "The Kid LAROI & Justin Bieber");
        assert_eq!(top3[1].artist_name, "Rihanna");
        assert_eq!(top3[2].artist_name, "Zedd & Alessia Cara");

        // 2) Wrong artist: NOT confident.
        let wrong_artist_ranked = vec![
            matched("10", "Evidências", "Chitãozinho & Xororó"),
            matched("11", "Evidências", "Daniel"),
        ];
        assert!(!is_confident("Evidências - Anitta", &wrong_artist_ranked));
        assert!(!is_confident("Blinding Lights - Drake", &[matched("12", "Blinding Lights", "The Weeknd")]));
    }

    #[test]
    fn spotify_album_preference_picks_track_from_matching_album() {
        let deluxe = itunes("Stay", "Rihanna", "Unapologetic (Deluxe)");
        let single_edit = itunes("Stay", "Rihanna", "Hits Compilation 2013");
        let query = "Stay - Rihanna";
        let score_deluxe = score_track_with_album(query, &deluxe, Some("Unapologetic (Deluxe)"));
        let score_comp = score_track_with_album(query, &single_edit, Some("Unapologetic (Deluxe)"));
        assert!(score_deluxe > score_comp + 150);
    }
}
