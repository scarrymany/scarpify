//! Synced lyrics from LRCLIB, with a local cache. No account and no API key.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::header::USER_AGENT;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::model::{Provider, Track};

const ENDPOINT: &str = "https://lrclib.net/api/get";
const USER_AGENT_VALUE: &str = "SCARPIFY (https://github.com/scarrymany/scarpify)";
/// A miss is remembered so a song without lyrics is not requested on every open.
const MISS_TTL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct CacheFile {
    entries: HashMap<String, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    lyrics: Lyrics,
    saved_at_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lrclib {
    instrumental: Option<bool>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

pub struct LyricsCache {
    path: PathBuf,
}

impl LyricsCache {
    pub fn open(dir: &Path) -> Self {
        Self { path: dir.join("lyrics-cache.json") }
    }

    pub async fn lookup(&self, http: &reqwest::Client, track: &Track) -> Result<Lyrics> {
        let key = cache_key(track);
        if let Some(hit) = self.cached(&key) {
            return Ok(hit);
        }
        let lyrics = fetch(http, track).await.unwrap_or(Lyrics {
            synced: None,
            plain: None,
            instrumental: false,
        });
        self.store(&key, &lyrics);
        Ok(lyrics)
    }

    fn cached(&self, key: &str) -> Option<Lyrics> {
        let file = read_cache(&self.path)?;
        let entry = file.entries.get(key)?;
        if entry.lyrics.synced.is_none() && entry.lyrics.plain.is_none() && !entry.lyrics.instrumental {
            let age = unix_ms().saturating_sub(entry.saved_at_ms);
            if age > MISS_TTL_MS {
                return None;
            }
        }
        Some(entry.lyrics.clone())
    }

    fn store(&self, key: &str, lyrics: &Lyrics) {
        let mut file = read_cache(&self.path).unwrap_or_default();
        file.entries.insert(key.to_string(), Entry { lyrics: lyrics.clone(), saved_at_ms: unix_ms() });
        if let Ok(json) = serde_json::to_vec_pretty(&file) {
            let _ = std::fs::write(&self.path, json);
        }
    }
}

async fn fetch(http: &reqwest::Client, track: &Track) -> Result<Lyrics> {
    let artist = track.artists.join(", ");
    let mut request = http
        .get(ENDPOINT)
        .header(USER_AGENT, USER_AGENT_VALUE)
        .query(&[("track_name", track.title.as_str()), ("artist_name", artist.as_str())]);
    if let Some(album) = track.album.as_deref().filter(|album| !album.is_empty()) {
        request = request.query(&[("album_name", album)]);
    }
    if let Some(duration) = track.duration_ms {
        let seconds = (duration / 1000).to_string();
        request = request.query(&[("duration", seconds.as_str())]);
    }
    let response = request.send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Lyrics { synced: None, plain: None, instrumental: false });
    }
    let body: Lrclib = response.error_for_status()?.json().await?;
    Ok(Lyrics {
        instrumental: body.instrumental.unwrap_or(false),
        plain: nonempty(body.plain_lyrics),
        synced: nonempty(body.synced_lyrics),
    })
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
    })
}

fn cache_key(track: &Track) -> String {
    format!("{}:{}", provider_name(track.provider), track.id)
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Youtube => "youtube",
        Provider::Soundcloud => "soundcloud",
        Provider::Spotify => "spotify",
    }
}

fn read_cache(path: &Path) -> Option<CacheFile> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// One LRC timestamp and the text that follows it. Empty text is an instrumental gap.
#[derive(Debug, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

pub fn parse_lrc(synced: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in synced.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let stamp = &rest[1..end];
            if let Some(ms) = parse_stamp(stamp) {
                stamps.push(ms);
                rest = rest[end + 1..].trim_start();
            } else {
                break;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        for time_ms in stamps {
            lines.push(LyricLine { time_ms, text: rest.to_string() });
        }
    }
    lines.sort_by_key(|line| line.time_ms);
    lines
}

fn parse_stamp(stamp: &str) -> Option<u64> {
    let (minutes, seconds) = stamp.split_once(':')?;
    let minutes: u64 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lines_and_gaps() {
        let lines = parse_lrc("[00:12.50] First\n[00:15.00][00:40.00] Shared\n[01:02.00]\n");
        assert_eq!(lines[0], LyricLine { time_ms: 12_500, text: "First".into() });
        assert_eq!(lines[1].time_ms, 15_000);
        assert_eq!(lines[2].time_ms, 40_000);
        assert_eq!(lines[2].text, "Shared");
        assert_eq!(lines[3], LyricLine { time_ms: 62_000, text: String::new() });
    }
}
