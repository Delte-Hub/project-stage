//! Persistent song-request history, requester ranking, and monthly/annual
//! retrospectives stored atomically in `data/history.json`.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::Result;
use chrono::{DateTime, Datelike, Utc};

use crate::models::{
    HistoryEntry, OriginBreakdown, RankingRow, RequestOrigin, RetrospectiveItem,
    RetrospectiveReport,
};

const MAX_HISTORY_ENTRIES: usize = 50_000;

pub struct HistoryStore {
    file: PathBuf,
    entries: Vec<HistoryEntry>,
}

impl HistoryStore {
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join("history.json");
        let entries = fs::read_to_string(&file)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<HistoryEntry>>(&raw).ok())
            .unwrap_or_default();
        Self { file, entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn append(&mut self, entry: HistoryEntry) -> Result<()> {
        self.entries.insert(0, entry);
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            self.entries.truncate(MAX_HISTORY_ENTRIES);
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(&self.entries)?;
        let temp = self.file.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        fs::rename(&temp, &self.file)?;
        Ok(())
    }

    pub fn query_history(
        &self,
        search: &str,
        origin_filter: Option<RequestOrigin>,
        limit: usize,
    ) -> Vec<HistoryEntry> {
        let needle = crate::services::queue_engine::normalize_text(search);
        let limit = limit.clamp(1, 500);
        self.entries
            .iter()
            .filter(|entry| {
                if let Some(expected) = origin_filter {
                    if entry.origin.unwrap_or(RequestOrigin::Chat) != expected {
                        return false;
                    }
                }
                if needle.is_empty() {
                    return true;
                }
                let hay = crate::services::queue_engine::normalize_text(&format!(
                    "{} {} {} {}",
                    entry.title, entry.artist, entry.album, entry.requested_by
                ));
                hay.contains(&needle)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn ranking(&self, year: Option<i32>, month: Option<u32>, limit: usize) -> Vec<RankingRow> {
        let mut counts: HashMap<String, (String, usize, String)> = HashMap::new();

        for entry in self.entries.iter().filter(|e| matches_period(e, year, month)) {
            let key = entry.requested_by.to_lowercase();
            let slot = counts.entry(key).or_insert_with(|| {
                (entry.requested_by.clone(), 0, entry.timestamp.clone())
            });
            slot.1 += 1;
            if entry.timestamp > slot.2 {
                slot.2 = entry.timestamp.clone();
                slot.0 = entry.requested_by.clone();
            }
        }

        let mut rows: Vec<RankingRow> = counts
            .into_values()
            .map(|(requester, count, last_requested_at)| RankingRow {
                requester,
                count,
                last_requested_at,
            })
            .collect();
        rows.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.requester.to_lowercase().cmp(&b.requester.to_lowercase()))
        });
        rows.truncate(limit.clamp(1, 100));
        rows
    }

    pub fn retrospective(
        &self,
        kind: &str,
        year: i32,
        month: Option<u32>,
    ) -> RetrospectiveReport {
        let is_monthly = kind.eq_ignore_ascii_case("monthly");
        let target_month = if is_monthly {
            Some(month.unwrap_or_else(|| Utc::now().month()).clamp(1, 12))
        } else {
            None
        };

        let mut years_set: HashSet<i32> = HashSet::new();
        let mut months_set: HashSet<String> = HashSet::new();
        for entry in &self.entries {
            if let Some(dt) = parse_timestamp(&entry.timestamp) {
                years_set.insert(dt.year());
                months_set.insert(format!("{:04}-{:02}", dt.year(), dt.month()));
            }
        }
        let now = Utc::now();
        years_set.insert(now.year());
        months_set.insert(format!("{:04}-{:02}", now.year(), now.month()));

        let mut available_years: Vec<i32> = years_set.into_iter().collect();
        available_years.sort_by(|a, b| b.cmp(a));
        let mut available_months: Vec<String> = months_set.into_iter().collect();
        available_months.sort_by(|a, b| b.cmp(a));

        let filtered: Vec<&HistoryEntry> = self
            .entries
            .iter()
            .filter(|e| matches_period(e, Some(year), target_month))
            .collect();

        let mut origins = OriginBreakdown::default();
        let mut unique_requesters: HashSet<String> = HashSet::new();
        let mut unique_tracks: HashSet<String> = HashSet::new();
        let mut track_counts: HashMap<String, (String, String, Option<String>, usize)> =
            HashMap::new();
        let mut artist_counts: HashMap<String, (String, Option<String>, usize)> = HashMap::new();
        let mut requester_counts: HashMap<String, (String, usize)> = HashMap::new();

        for entry in &filtered {
            match entry.origin.unwrap_or(RequestOrigin::Chat) {
                RequestOrigin::Chat => origins.chat += 1,
                RequestOrigin::ChannelPoints => origins.channel_points += 1,
                RequestOrigin::PixGg => origins.pixgg += 1,
                RequestOrigin::Bits => origins.bits += 1,
            }
            unique_requesters.insert(entry.requested_by.to_lowercase());

            let track_key = if !entry.track_id.trim().is_empty() {
                entry.track_id.clone()
            } else {
                format!("{}|{}", entry.title.to_lowercase(), entry.artist.to_lowercase())
            };
            unique_tracks.insert(track_key.clone());

            let t = track_counts.entry(track_key).or_insert_with(|| {
                (
                    entry.title.clone(),
                    entry.artist.clone(),
                    entry.artwork_url.clone(),
                    0,
                )
            });
            t.3 += 1;
            if t.2.is_none() && entry.artwork_url.is_some() {
                t.2 = entry.artwork_url.clone();
            }

            if !entry.artist.trim().is_empty() {
                let a = artist_counts
                    .entry(entry.artist.to_lowercase())
                    .or_insert_with(|| (entry.artist.clone(), entry.artwork_url.clone(), 0));
                a.2 += 1;
                if a.1.is_none() && entry.artwork_url.is_some() {
                    a.1 = entry.artwork_url.clone();
                }
            }

            let r = requester_counts
                .entry(entry.requested_by.to_lowercase())
                .or_insert_with(|| (entry.requested_by.clone(), 0));
            r.1 += 1;
        }

        let mut top_tracks: Vec<RetrospectiveItem> = track_counts
            .into_values()
            .map(|(label, secondary, artwork_url, count)| RetrospectiveItem {
                label,
                secondary,
                count,
                artwork_url,
            })
            .collect();
        top_tracks.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
        top_tracks.truncate(5);

        let mut top_artists: Vec<RetrospectiveItem> = artist_counts
            .into_values()
            .map(|(label, artwork_url, count)| RetrospectiveItem {
                label,
                secondary: String::new(),
                count,
                artwork_url,
            })
            .collect();
        top_artists.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
        top_artists.truncate(5);

        let mut top_requesters: Vec<RetrospectiveItem> = requester_counts
            .into_values()
            .map(|(label, count)| RetrospectiveItem {
                label,
                secondary: String::new(),
                count,
                artwork_url: None,
            })
            .collect();
        top_requesters.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
        top_requesters.truncate(5);

        let period_label = if let Some(m) = target_month {
            format!("{} de {}", month_name_pt(m), year)
        } else {
            format!("Retrospectiva {year}")
        };

        RetrospectiveReport {
            kind: if is_monthly {
                "monthly".to_string()
            } else {
                "annual".to_string()
            },
            year,
            month: target_month,
            period_label,
            total_requests: filtered.len(),
            unique_requesters: unique_requesters.len(),
            unique_tracks: unique_tracks.len(),
            origins,
            top_tracks,
            top_artists,
            top_requesters,
            available_years,
            available_months,
        }
    }
}

fn parse_timestamp(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn matches_period(entry: &HistoryEntry, year: Option<i32>, month: Option<u32>) -> bool {
    if year.is_none() && month.is_none() {
        return true;
    }
    let Some(dt) = parse_timestamp(&entry.timestamp) else {
        return false;
    };
    if let Some(y) = year {
        if dt.year() != y {
            return false;
        }
    }
    if let Some(m) = month {
        if dt.month() != m {
            return false;
        }
    }
    true
}

fn month_name_pt(month: u32) -> &'static str {
    match month {
        1 => "Janeiro",
        2 => "Fevereiro",
        3 => "Março",
        4 => "Abril",
        5 => "Maio",
        6 => "Junho",
        7 => "Julho",
        8 => "Agosto",
        9 => "Setembro",
        10 => "Outubro",
        11 => "Novembro",
        12 => "Dezembro",
        _ => "Mês",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(ts: &str, user: &str, title: &str, artist: &str, origin: RequestOrigin) -> HistoryEntry {
        HistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: ts.to_string(),
            requested_by: user.to_string(),
            track_id: format!("{title}-{artist}"),
            title: title.to_string(),
            artist: artist.to_string(),
            album: String::new(),
            artwork_url: None,
            origin: Some(origin),
            paid_amount_label: None,
        }
    }

    #[test]
    fn computes_ranking_and_monthly_and_annual_retrospectives_with_all_four_origins() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = HistoryStore::load(dir.path());
        store.append(sample("2026-12-01T18:00:00Z", "Luna", "Supernova", "aespa", RequestOrigin::Chat)).unwrap();
        store.append(sample("2026-12-02T18:00:00Z", "Luna", "Supernova", "aespa", RequestOrigin::PixGg)).unwrap();
        store.append(sample("2026-12-03T18:00:00Z", "Cristal", "Magnetic", "ILLIT", RequestOrigin::Bits)).unwrap();
        store.append(sample("2026-11-10T18:00:00Z", "Bia", "Whiplash", "aespa", RequestOrigin::ChannelPoints)).unwrap();

        // Reload from disk to verify persistence
        let reloaded = HistoryStore::load(dir.path());
        assert_eq!(reloaded.len(), 4);

        let monthly = reloaded.retrospective("monthly", 2026, Some(12));
        assert_eq!(monthly.total_requests, 3);
        assert_eq!(monthly.origins.chat, 1);
        assert_eq!(monthly.origins.pixgg, 1);
        assert_eq!(monthly.origins.bits, 1);
        assert_eq!(monthly.origins.channel_points, 0);
        assert_eq!(monthly.top_tracks[0].label, "Supernova");
        assert_eq!(monthly.top_requesters[0].label, "Luna");

        let annual = reloaded.retrospective("annual", 2026, None);
        assert_eq!(annual.total_requests, 4);
        assert_eq!(annual.origins.channel_points, 1);
        assert_eq!(annual.top_artists[0].label, "aespa");
        assert_eq!(annual.top_artists[0].count, 3);
    }
}
