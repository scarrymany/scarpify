//! Names the music in a recording through Shazam.
//!
//! There is no public API. This is the request of its Android app, as documented by SongRec
//! (https://github.com/marin-m/SongRec); only a fingerprint leaves the computer, not the audio.

mod fingerprint;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::error::Result;
pub use fingerprint::SAMPLE_RATE;

const SEARCH_URL: &str = "https://amp.shazam.com/discovery/v5/en/US/android/-/tag";
const SIGNATURE_URI: &str = "data:audio/vnd.shazam.sig;base64,";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Shazam searches by recordings of up to twelve seconds.
const WINDOW: usize = 12 * SAMPLE_RATE as usize;
/// Shazam turns away clients that send about twenty searches in a row.
const MAX_WINDOWS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// International code of this exact recording.
    pub isrc: Option<String>,
}

impl Song {
    /// Whether the title names this song, maybe in another version, like "Halo (Live)".
    pub fn has_title(&self, title: &str) -> bool {
        overlap(&self.title, title)
    }

    pub fn has_exact_title(&self, title: &str) -> bool {
        words(&self.title) == words(title)
    }

    pub fn is_by(&self, artist: &str) -> bool {
        overlap(&self.artist, artist)
    }

    /// Whether a title like "Artist - Song" mentions who made this one.
    pub fn is_credited_in(&self, title: &str) -> bool {
        words(title).contains(&words(&self.artist))
    }
}

fn overlap(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    a.contains(&b) || b.contains(&a)
}

/// Lowercase words without punctuation, padded so that one never matches inside another.
fn words(text: &str) -> String {
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    format!(" {} ", words.join(" "))
}

#[derive(Deserialize)]
struct Answer {
    track: Option<Match>,
}

#[derive(Deserialize)]
struct Match {
    title: String,
    #[serde(rename = "subtitle")]
    artist: String,
    isrc: Option<String>,
}

/// Names the song in mono samples taken at `SAMPLE_RATE`. `credited` is the music the video
/// itself claims to use, the answer when nothing is recognized.
pub async fn recognize(http: &Client, samples: &[f32], credited: Option<Song>) -> Result<Option<Song>> {
    for window in windows(samples) {
        match recognize_window(http, window, credited.as_ref()).await {
            Ok(None) => {}
            Err(_) if credited.is_some() => break,
            result => return result,
        }
    }
    Ok(credited)
}

async fn recognize_window(http: &Client, window: &[f32], credited: Option<&Song>) -> Result<Option<Song>> {
    let Some(song) = search(http, window).await? else { return Ok(None) };
    if credited.is_some_and(|credited| credited.has_title(&song.title)) {
        return Ok(Some(song));
    }
    // Speech and remixes can match an unrelated song by coincidence. A real match holds for
    // a part of the recording as well.
    let part = &window[window.len() / 4..];
    let again = search(http, part).await?;
    Ok(again.filter(|again| song.has_title(&again.title)))
}

/// Splits a recording into pieces to search by, spread evenly over its length.
fn windows(samples: &[f32]) -> impl Iterator<Item = &[f32]> {
    let count = samples.len().div_ceil(WINDOW).min(MAX_WINDOWS);
    let last_start = samples.len().saturating_sub(WINDOW);
    (0..count).map(move |index| {
        let start = last_start * index / (count - 1).max(1);
        &samples[start..samples.len().min(start + WINDOW)]
    })
}

async fn search(http: &Client, samples: &[f32]) -> Result<Option<Song>> {
    let Some(signature) = fingerprint::signature(samples) else { return Ok(None) };
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let request = json!({
        "signature": {
            "samplems": samples.len() * 1000 / SAMPLE_RATE as usize,
            "timestamp": timestamp,
            "uri": format!("{SIGNATURE_URI}{}", STANDARD.encode(signature)),
        },
        "timestamp": timestamp,
    });

    let response = http
        .post(format!("{SEARCH_URL}/{}/{}", Uuid::new_v4(), Uuid::new_v4()))
        .timeout(REQUEST_TIMEOUT)
        .json(&request)
        .send()
        .await?;
    let answer: Answer = response.error_for_status()?.json().await?;
    Ok(answer.track.map(|found| Song {
        title: found.title,
        artist: found.artist,
        isrc: found.isrc,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: usize = SAMPLE_RATE as usize;

    fn song(artist: &str, title: &str) -> Song {
        Song { title: title.into(), artist: artist.into(), isrc: None }
    }

    /// Start and length of every window, in seconds.
    fn spans(seconds: usize) -> Vec<(usize, usize)> {
        let samples = vec![0.0; seconds * SECOND];
        windows(&samples)
            .map(|window| {
                let start = window.as_ptr() as usize - samples.as_ptr() as usize;
                (start / size_of::<f32>() / SECOND, window.len() / SECOND)
            })
            .collect()
    }

    #[test]
    fn windows_cover_the_whole_recording() {
        assert_eq!(spans(0), []);
        assert_eq!(spans(8), [(0, 8)]);
        assert_eq!(spans(12), [(0, 12)]);
        assert_eq!(spans(20), [(0, 12), (8, 12)]);
        assert_eq!(spans(180), [(0, 12), (42, 12), (84, 12), (126, 12), (168, 12)]);
    }

    #[test]
    fn compares_titles_by_whole_words() {
        let halo = song("Beyoncé", "Halo");
        assert!(halo.has_exact_title("HALO!"));
        assert!(halo.has_title("Halo (Live)") && !halo.has_exact_title("Halo (Live)"));
        assert!(!song("Someone", "Go").has_title("Gorgeous"));
        assert!(!halo.has_title("???"));
    }

    #[test]
    fn finds_the_artist_in_names_and_titles() {
        let duet = song("The Weeknd & Ariana Grande", "Save Your Tears");
        assert!(duet.is_by("Ariana Grande") && !duet.is_by("The Weekend"));

        let numb = song("Linkin Park", "Numb");
        assert!(numb.is_credited_in("LINKIN PARK - Numb (sped up)"));
        assert!(!numb.is_credited_in("Park"));
    }
}
