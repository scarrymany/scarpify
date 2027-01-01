mod clip;
pub mod soundcloud;
pub mod spotify;
pub mod youtube;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use reqwest::Url;

use reqwest::{Client, StatusCode};

use crate::audio::listen::listen;
use crate::audio::stream::MediaSource;
use crate::error::{Error, Result};
use crate::model::{ArtistPage, Collection, PlaylistProviderResult, PlaylistSummary, Provider, ProviderResult, Recognition, Track};
use crate::shazam::{self, Song};
use clip::{Clip, Link};
use soundcloud::SoundCloud;
use youtube::Youtube;

pub const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// Candidates further apart than this are likely a different edit (live, extended, etc.).
const MATCH_DURATION_TOLERANCE_MS: u64 = 15_000;
const MATCH_CANDIDATES: usize = 5;
/// A cached stream must stay valid at least this long, or playback could start and then fail.
const EXPIRY_MARGIN: Duration = Duration::from_secs(30);
/// Lifetime assumed for signed URLs whose expiry cannot be read.
const FALLBACK_LIFETIME: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub struct ResolvedStream {
    pub source: MediaSource,
    pub format_hint: &'static str,
    pub gain: f32,
}

pub struct Sources {
    http: Client,
    youtube: Youtube,
    soundcloud: SoundCloud,
    /// Spotify URI -> matched YouTube video id, so replays skip the search.
    spotify_matches: Mutex<HashMap<String, String>>,
    /// Streams resolved ahead of time (hover, next in queue) so playback starts instantly,
    /// with the moment their signed URL expires.
    streams: Mutex<HashMap<String, (SystemTime, ResolvedStream)>>,
}

impl Sources {
    pub fn http(&self) -> &Client {
        &self.http
    }

    pub fn new(http: Client, storage_dir: PathBuf) -> Result<Self> {
        Ok(Self {
            youtube: Youtube::new(http.clone(), storage_dir)?,
            soundcloud: SoundCloud::new(http.clone()),
            http,
            spotify_matches: Mutex::default(),
            streams: Mutex::default(),
        })
    }

    /// Fetches per-session tokens up front so the first search and play are not slower.
    pub async fn warm_up(&self) {
        if cfg!(feature = "smoke-test") { return; }
        let _ = tokio::join!(self.youtube.warm_up(), self.soundcloud.warm_up());
    }

    pub async fn search_youtube(&self, query: &str) -> ProviderResult {
        #[cfg(feature = "smoke-test")]
        if !query.is_empty() {
            return ProviderResult {
                tracks: crate::fixtures::tracks(),
                artists: vec![],
                playlists: vec![],
                error: None,
            };
        }
        let (tracks, artists, playlists) = tokio::join!(
            self.youtube.search(query),
            self.youtube.search_artists(query),
            self.youtube.search_playlists(query),
        );
        ProviderResult {
            tracks: tracks.as_ref().cloned().unwrap_or_default(),
            artists: artists.unwrap_or_default(),
            playlists: playlists.unwrap_or_default(),
            error: tracks.err().map(|err| err.to_string()),
        }
    }

    pub async fn search_soundcloud(&self, query: &str) -> ProviderResult {
        if cfg!(feature = "smoke-test") {
            return ProviderResult { tracks: vec![], artists: vec![], playlists: vec![], error: None };
        }
        let (tracks, artists, playlists) = tokio::join!(
            self.soundcloud.search(query),
            self.soundcloud.search_artists(query),
            self.soundcloud.search_playlists(query),
        );
        ProviderResult {
            tracks: tracks.as_ref().cloned().unwrap_or_default(),
            artists: artists.unwrap_or_default(),
            playlists: playlists.unwrap_or_default(),
            error: tracks.err().map(|err| err.to_string()),
        }
    }

    pub async fn artist(&self, provider: Provider, id: &str) -> Result<ArtistPage> {
        #[cfg(feature = "smoke-test")]
        if !id.is_empty() {
            let tracks = crate::fixtures::tracks();
            return Ok(ArtistPage {
                artist: crate::model::Artist {
                    id: id.into(),
                    provider,
                    name: "Offline artist".into(),
                    artwork: None,
                },
                header: None,
                description: None,
                popular: tracks.clone(),
                songs: tracks,
                releases: vec![],
                featuring: vec![],
                similar: vec![],
            });
        }
        match provider {
            Provider::Youtube => self.youtube.artist(id).await,
            Provider::Soundcloud => self.soundcloud.artist(id).await,
            Provider::Spotify => Err(Error::UnsupportedLink),
        }
    }

    pub async fn release(&self, provider: Provider, id: &str) -> Result<Collection> {
        #[cfg(feature = "smoke-test")]
        if !id.is_empty() { return Ok(crate::fixtures::collection()); }
        match provider {
            Provider::Youtube if id.starts_with("MPREb") => {
                self.youtube.import(&format!("https://music.youtube.com/browse/{id}")).await
            }
            Provider::Youtube => {
                self.youtube.import(&format!("https://music.youtube.com/playlist?list={id}")).await
            }
            Provider::Soundcloud => self.soundcloud.playlist(id).await,
            Provider::Spotify => Err(Error::UnsupportedLink),
        }
    }

    /// Finds YouTube Music playlists associated with `track` by artist and title.
    pub async fn track_playlists_youtube(&self, track: &Track) -> PlaylistProviderResult {
        if cfg!(feature = "smoke-test") {
            return PlaylistProviderResult { playlists: vec![], error: None };
        }
        let query = track_playlist_query(track);
        if query.is_empty() {
            return PlaylistProviderResult { playlists: vec![], error: None };
        }
        match self.youtube.search_playlists(&query).await {
            Ok(list) if !list.is_empty() => PlaylistProviderResult { playlists: list, error: None },
            Ok(_) => {
                let title = track.title.trim();
                if title.is_empty() || title == query {
                    return PlaylistProviderResult { playlists: vec![], error: None };
                }
                match self.youtube.search_playlists(title).await {
                    Ok(playlists) => PlaylistProviderResult { playlists, error: None },
                    Err(err) => PlaylistProviderResult { playlists: vec![], error: Some(err.to_string()) },
                }
            }
            Err(err) => PlaylistProviderResult { playlists: vec![], error: Some(err.to_string()) },
        }
    }

    /// Finds SoundCloud playlists containing `track` via `/tracks/{id}/playlists_without_albums`
    /// (matching cross-provider tracks first), supplemented with playlist search results.
    pub async fn track_playlists_soundcloud(&self, track: &Track) -> PlaylistProviderResult {
        if cfg!(feature = "smoke-test") {
            return PlaylistProviderResult { playlists: vec![], error: None };
        }
        let query = track_playlist_query(track);
        let (exact_res, search_res) = if track.provider == Provider::Soundcloud {
            tokio::join!(
                self.soundcloud.track_playlists(&track.id),
                async {
                    if query.is_empty() {
                        Ok(Vec::new())
                    } else {
                        self.soundcloud.search_playlists(&query).await
                    }
                }
            )
        } else if query.is_empty() {
            (Ok(Vec::new()), Ok(Vec::new()))
        } else {
            let (matched, searched) = tokio::join!(
                self.match_on_soundcloud(track, &query),
                self.soundcloud.search_playlists(&query),
            );
            let exact = match matched {
                Some(sc_id) => self.soundcloud.track_playlists(&sc_id).await,
                None => Ok(Vec::new()),
            };
            (exact, searched)
        };

        match (exact_res, search_res) {
            (Err(err), Err(_)) => PlaylistProviderResult {
                playlists: vec![],
                error: Some(err.to_string()),
            },
            (exact, searched) => PlaylistProviderResult {
                playlists: merge_playlist_lists(exact.unwrap_or_default(), searched.unwrap_or_default(), 16),
                error: None,
            },
        }
    }

    async fn match_on_soundcloud(&self, track: &Track, query: &str) -> Option<String> {
        let candidates = self.soundcloud.search(query).await.ok()?;
        candidates
            .iter()
            .take(MATCH_CANDIDATES)
            .find(|candidate| is_confident_track_match(track, candidate))
            .map(|candidate| candidate.id.clone())
    }

    /// Tracks similar to `track`. YouTube uses its radio mix. SoundCloud uses related tracks.
    /// A Spotify import is matched to a YouTube video first, then that video's radio is used.
    pub async fn similar(&self, track: &Track) -> Vec<Track> {
        #[cfg(feature = "smoke-test")]
        if track.id.starts_with("scarpify-test-") { return crate::fixtures::tracks(); }
        let found = match track.provider {
            Provider::Youtube => self.youtube.radio(&track.id).await,
            Provider::Soundcloud => self.soundcloud.related(&track.id).await,
            Provider::Spotify => match self.match_on_youtube(track).await {
                Ok(video_id) => self.youtube.radio(&video_id).await,
                Err(err) => Err(err),
            },
        };
        found.unwrap_or_default()
    }

    /// Imports a playlist or album, picking the service from the link.
    pub async fn import(&self, link: &str) -> Result<Collection> {
        #[cfg(feature = "smoke-test")]
        if !link.is_empty() { return Ok(crate::fixtures::collection()); }
        let link = link.trim();
        if link.contains("spotify") {
            spotify::import(&self.http, link).await
        } else if link.contains("soundcloud.com") {
            self.soundcloud.import(link).await
        } else if link.contains("youtube.com") || link.contains("youtu.be") {
            self.youtube.import(link).await
        } else {
            Err(Error::UnsupportedLink)
        }
    }

    /// Names the music in a short video and finds it among the tracks that can be played.
    pub async fn recognize(&self, link: &str) -> Result<Recognition> {
        let song = match self.name_music(link).await {
            Ok(Some(song)) => song,
            // A video without sound has nothing to decode.
            Ok(None) | Err(Error::Decode(_)) => return Ok(Recognition::Unknown),
            Err(Error::Unavailable(_)) => return Ok(Recognition::Unavailable),
            Err(Error::Throttled) => return Ok(Recognition::Throttled),
            Err(Error::Http(err)) if err.status() == Some(StatusCode::TOO_MANY_REQUESTS) => {
                return Ok(Recognition::Throttled)
            }
            Err(err) => return Err(err),
        };
        Ok(match self.find_song(&song).await {
            Some(track) => Recognition::Found { track },
            None => Recognition::NotPlayable { title: song.title, artist: song.artist },
        })
    }

    async fn name_music(&self, link: &str) -> Result<Option<Song>> {
        let clip = match clip::parse_link(link).ok_or(Error::UnsupportedLink)? {
            Link::Tiktok(url) => clip::tiktok(&self.http, url).await?,
            Link::Instagram(url) => clip::instagram(&self.http, url).await?,
            Link::Youtube(id) => Clip { audio: self.youtube.stream(&id).await?.source, credited: None },
        };
        let samples = match listen(&self.http, clip.audio, shazam::SAMPLE_RATE).await {
            Err(_) if clip.credited.is_some() => Vec::new(),
            samples => samples?,
        };
        shazam::recognize(&self.http, &samples, clip.credited).await
    }

    /// Looks for the exact recording first, then for the closest one by name. A service that
    /// fails to answer counts as one that does not have the song.
    async fn find_song(&self, song: &Song) -> Option<Track> {
        if let Some(isrc) = &song.isrc {
            let first = self.youtube.search(isrc).await.unwrap_or_default().into_iter().next();
            // An unknown code brings up unrelated tracks, and a known one may be transliterated.
            if let Some(track) = first.filter(|t| is_by_artist(song, t) || song.has_exact_title(&t.title)) {
                return Some(track);
            }
        }

        let query = format!("{} {}", song.artist, song.title);
        let on_youtube = self.youtube.search(&query).await.unwrap_or_default();
        if let Some(track) = closest(song, on_youtube) {
            return Some(track);
        }
        closest(song, self.soundcloud.search(&query).await.unwrap_or_default())
    }

    /// Returns a cached stream when one was prefetched and is still valid, resolving otherwise.
    pub async fn stream(&self, track: &Track) -> Result<ResolvedStream> {
        #[cfg(feature = "smoke-test")]
        if track.id.starts_with("scarpify-test-") {
            return Ok(ResolvedStream { source: MediaSource::Memory { data: crate::fixtures::AUDIO }, format_hint: "mp3", gain: 1.0 });
        }
        let key = stream_key(track);
        let cached = lock(&self.streams)
            .get(&key)
            .filter(|(expires, _)| is_fresh(*expires))
            .map(|(_, stream)| stream.clone());
        if let Some(stream) = cached {
            return Ok(stream);
        }

        let stream = self.resolve(track).await?;
        let expires = url_expiry(stream.source.url());
        let mut streams = lock(&self.streams);
        streams.retain(|_, (expires, _)| is_fresh(*expires));
        streams.insert(key, (expires, stream.clone()));
        Ok(stream)
    }

    /// Drops a cached stream, e.g. after the CDN refused it.
    pub fn forget_stream(&self, track: &Track) {
        lock(&self.streams).remove(&stream_key(track));
    }

    async fn resolve(&self, track: &Track) -> Result<ResolvedStream> {
        match track.provider {
            Provider::Youtube => self.youtube.stream(&track.id).await,
            Provider::Soundcloud => self.soundcloud.stream(&track.id).await,
            Provider::Spotify => {
                let video_id = self.match_on_youtube(track).await?;
                self.youtube.stream(&video_id).await
            }
        }
    }

    async fn match_on_youtube(&self, track: &Track) -> Result<String> {
        if let Some(id) = lock(&self.spotify_matches).get(&track.id) {
            return Ok(id.clone());
        }

        let query = format!("{} {}", track.artists.join(" "), track.title);
        let candidates = self.youtube.search(&query).await?;
        let best = candidates
            .iter()
            .take(MATCH_CANDIDATES)
            .filter_map(|c| {
                let diff = c.duration_ms?.abs_diff(track.duration_ms?);
                (diff <= MATCH_DURATION_TOLERANCE_MS).then_some((diff, c))
            })
            .min_by_key(|(diff, _)| *diff)
            .map(|(_, c)| c)
            .or_else(|| candidates.first())
            .ok_or_else(|| Error::Unavailable("no match found on YouTube Music".into()))?;

        lock(&self.spotify_matches).insert(track.id.clone(), best.id.clone());
        Ok(best.id.clone())
    }
}

/// Uploads on SoundCloud often name the artist only in the title.
fn is_by_artist(song: &Song, track: &Track) -> bool {
    track.artists.iter().any(|artist| song.is_by(artist)) || song.is_credited_in(&track.title)
}

/// Picks any version by the same artist, preferably the plain one. Under an unfamiliar name,
/// maybe a transliterated one, only the exact title counts.
fn closest(song: &Song, tracks: Vec<Track>) -> Option<Track> {
    tracks
        .into_iter()
        .map(|track| (is_by_artist(song, &track), song.has_exact_title(&track.title), track))
        .filter(|(by_artist, exact, track)| *exact || (*by_artist && song.has_title(&track.title)))
        // Services list the best results first, while `max_by_key` picks the last of equals.
        .rev()
        .max_by_key(|(by_artist, exact, _)| (*by_artist, *exact))
        .map(|(_, _, track)| track)
}

fn is_fresh(expires: SystemTime) -> bool {
    SystemTime::now() + EXPIRY_MARGIN < expires
}

/// When a signed stream URL stops working: YouTube puts it in `expire`, SoundCloud's
/// CloudFront URLs in the `DateLessThan` condition of the base64 `Policy`.
fn url_expiry(url: &str) -> SystemTime {
    let fallback = SystemTime::now() + FALLBACK_LIFETIME;
    let Ok(url) = Url::parse(url) else { return fallback };

    let epoch = url.query_pairs().find_map(|(key, value)| match key.as_ref() {
        "expire" => value.parse::<u64>().ok(),
        "Policy" => policy_epoch(&value),
        _ => None,
    });
    epoch.map_or(fallback, |secs| UNIX_EPOCH + Duration::from_secs(secs))
}

fn policy_epoch(policy: &str) -> Option<u64> {
    // CloudFront's URL-safe alphabet swaps these characters of standard base64.
    let standard: String = policy
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '=',
            '~' => '/',
            other => other,
        })
        .collect();
    let json = base64::engine::general_purpose::STANDARD.decode(standard).ok()?;
    let policy: serde_json::Value = serde_json::from_slice(&json).ok()?;
    policy
        .pointer("/Statement/0/Condition/DateLessThan/AWS:EpochTime")?
        .as_u64()
}

fn stream_key(track: &Track) -> String {
    format!("{:?}:{}", track.provider, track.id)
}

fn normalize_words(value: &str) -> Vec<String> {
    value
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Builds a concise `artist title` query without duplicating the artist if already in the title.
fn track_playlist_query(track: &Track) -> String {
    let title = track.title.trim();
    let artist = track.artists.first().map(|a| a.trim()).unwrap_or("");
    if artist.is_empty() {
        return title.to_owned();
    }
    if title.is_empty() {
        return artist.to_owned();
    }
    let title_lower = title.to_lowercase();
    let artist_lower = artist.to_lowercase();
    if title_lower.contains(&artist_lower) {
        title.to_owned()
    } else {
        format!("{artist} {title}")
    }
}

fn is_confident_track_match(source: &Track, candidate: &Track) -> bool {
    if let (Some(a), Some(b)) = (source.duration_ms, candidate.duration_ms) {
        if a.abs_diff(b) > MATCH_DURATION_TOLERANCE_MS {
            return false;
        }
    }
    let title_words = normalize_words(&source.title);
    if title_words.is_empty() {
        return false;
    }
    let haystack = normalize_words(&format!("{} {}", candidate.artists.join(" "), candidate.title));
    let matched = title_words.iter().filter(|word| haystack.contains(word)).count();
    matched * 2 >= title_words.len()
}

fn merge_playlist_lists(
    primary: Vec<PlaylistSummary>,
    secondary: Vec<PlaylistSummary>,
    limit: usize,
) -> Vec<PlaylistSummary> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in primary.into_iter().chain(secondary) {
        if out.len() >= limit {
            break;
        }
        let key = (item.provider, item.id.clone());
        if seen.insert(key) {
            out.push(item);
        }
    }
    out
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use crate::audio::stream::{download, StreamBuffer, StreamReader};
    use rodio::decoder::DecoderBuilder;
    use rodio::Source;

    const DECODE_SECONDS: usize = 5;
    const SEEK_TO_SECONDS: u64 = 60;

    fn decode_some(stream: ResolvedStream) -> usize {
        let buffer = StreamBuffer::new();
        let runtime = tauri::async_runtime::handle();
        runtime.spawn(download(Client::new(), stream.source, buffer.clone()));
        buffer.wait_for(128 * 1024).unwrap();
        if buffer.total_len().is_none() {
            buffer.wait_for(usize::MAX).unwrap();
        }
        let mut builder = DecoderBuilder::new()
            .with_data(StreamReader::new(buffer.clone()))
            .with_hint(stream.format_hint)
            .with_seekable(true);
        if let Some(len) = buffer.total_len() {
            builder = builder.with_byte_len(len);
        }
        let mut decoder = builder.build().expect("decoder");
        let rate = decoder.sample_rate().get() as usize;
        let channels = decoder.channels().get() as usize;
        decoder
            .try_seek(std::time::Duration::from_secs(SEEK_TO_SECONDS))
            .expect("seek");
        let samples = decoder.take(rate * channels * DECODE_SECONDS).count();
        // Some streams are cut after the first megabyte; only a full download proves playback.
        buffer.wait_for(usize::MAX).expect("stream download was cut short");
        assert_eq!(buffer.total_len(), Some(buffer.downloaded_len()));
        samples / (rate * channels)
    }

    #[test]
    #[ignore = "requires network access"]
    fn plays_tracks_from_every_provider() {
        let dir = std::env::temp_dir().join("scarpify-live-test");
        std::fs::create_dir_all(&dir).unwrap();
        let sources = Sources::new(Client::new(), dir).unwrap();

        let youtube = tauri::async_runtime::block_on(sources.search_youtube("daft punk get lucky"));
        let soundcloud = tauri::async_runtime::block_on(sources.search_soundcloud("daft punk get lucky"));
        assert!(youtube.error.is_none(), "{:?}", youtube.error);
        assert!(soundcloud.error.is_none(), "{:?}", soundcloud.error);

        let playlist = tauri::async_runtime::block_on(
            sources.import("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"),
        )
        .unwrap();
        println!("spotify: {} ({} tracks)", playlist.name, playlist.tracks.len());

        for track in [
            &youtube.tracks[0],
            &soundcloud.tracks[0],
            &playlist.tracks[0],
        ] {
            let stream = tauri::async_runtime::block_on(sources.stream(track)).unwrap();
            let seconds = decode_some(stream);
            println!("{:?} {} - {}: decoded {seconds}s", track.provider, track.artists.join(", "), track.title);
            assert_eq!(seconds, DECODE_SECONDS);
        }
    }
}


#[cfg(test)]
mod live_import_tests {
    use super::*;

    #[test]
    #[ignore = "requires network access"]
    fn imports_playlists_from_every_provider() {
        let dir = std::env::temp_dir().join("scarpify-live-test");
        let sources = Sources::new(Client::new(), dir).unwrap();
        for link in [
            "https://soundcloud.com/dabbackwood/sets/crests",
            "https://music.youtube.com/playlist?list=RDCLAK5uy_kmPRjHDECIcuVwnKsx2Ng7fyNgFKWNJFs",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
        ] {
            let collection = tauri::async_runtime::block_on(sources.import(link)).unwrap();
            let distinct_covers: std::collections::HashSet<_> =
                collection.tracks.iter().filter_map(|t| t.artwork.as_deref()).collect();
            println!(
                "{:?} '{}' by {:?}: {} tracks, {} distinct covers",
                collection.provider,
                collection.name,
                collection.owner,
                collection.tracks.len(),
                distinct_covers.len()
            );
            assert!(!collection.tracks.is_empty());
        }
    }

    #[test]
    #[ignore = "requires network access"]
    fn searches_and_loads_playlists_for_track() {
        let dir = std::env::temp_dir().join("scarpify-live-playlist-test");
        std::fs::create_dir_all(&dir).unwrap();
        let sources = Sources::new(Client::new(), dir).unwrap();

        let yt = tauri::async_runtime::block_on(sources.search_youtube("daft punk get lucky"));
        let sc = tauri::async_runtime::block_on(sources.search_soundcloud("daft punk get lucky"));
        println!("search youtube playlists: {}, soundcloud playlists: {}", yt.playlists.len(), sc.playlists.len());
        assert!(yt.error.is_none(), "{:?}", yt.error);
        assert!(sc.error.is_none(), "{:?}", sc.error);
        assert!(!yt.playlists.is_empty(), "expected YouTube Music playlists");
        assert!(!sc.playlists.is_empty(), "expected SoundCloud playlists");

        let seed = &yt.tracks[0];
        let yt_for_track = tauri::async_runtime::block_on(sources.track_playlists_youtube(seed));
        let sc_for_track = tauri::async_runtime::block_on(sources.track_playlists_soundcloud(seed));
        let verified_count = sc_for_track.playlists.iter().filter(|p| p.verified_track).count();
        println!(
            "track playlists for '{}': yt={}, sc={} (verified={})",
            seed.title,
            yt_for_track.playlists.len(),
            sc_for_track.playlists.len(),
            verified_count
        );
        assert!(yt_for_track.error.is_none(), "{:?}", yt_for_track.error);
        assert!(sc_for_track.error.is_none(), "{:?}", sc_for_track.error);
        assert!(!yt_for_track.playlists.is_empty());
        assert!(!sc_for_track.playlists.is_empty());

        let opened_yt = tauri::async_runtime::block_on(sources.release(Provider::Youtube, &yt.playlists[0].id)).unwrap();
        let opened_sc = tauri::async_runtime::block_on(sources.release(Provider::Soundcloud, &sc.playlists[0].id)).unwrap();
        println!("opened yt '{}' ({} tracks), sc '{}' ({} tracks)", opened_yt.name, opened_yt.tracks.len(), opened_sc.name, opened_sc.tracks.len());
        assert!(!opened_yt.tracks.is_empty());
        assert!(!opened_sc.tracks.is_empty());
    }
}

#[cfg(test)]
mod live_recognition_tests {
    use super::*;

    #[test]
    #[ignore = "requires network access"]
    fn names_the_music_in_videos_from_every_service() {
        let dir = std::env::temp_dir().join("scarpify-live-test");
        std::fs::create_dir_all(&dir).unwrap();
        let sources = Sources::new(Client::new(), dir).unwrap();
        for (link, title) in [
            ("https://www.tiktok.com/@charlidamelio/video/7722545071563820319", "Angel Of My Dreams"),
            ("https://www.instagram.com/reel/CDUMkliABpa/", "Womxn"),
            ("https://www.youtube.com/shorts/1Z7CrCuWfE8", "BAILA LENTO (Super Slowed)"),
        ] {
            let recognition = tauri::async_runtime::block_on(sources.recognize(link)).unwrap();
            println!("{link}: {recognition:?}");
            assert!(matches!(recognition, Recognition::Found { track } if track.title == title));
        }
    }
}

#[cfg(test)]
mod matching_tests {
    use super::*;

    fn song(artist: &str, title: &str) -> Song {
        Song { title: title.into(), artist: artist.into(), isrc: None }
    }

    /// The artist and title of the closest among tracks given as such pairs.
    fn choose(song: &Song, tracks: &[(&str, &str)]) -> Option<String> {
        let tracks = tracks
            .iter()
            .map(|(artist, title)| Track {
                id: String::new(),
                provider: Provider::Youtube,
                title: (*title).to_owned(),
                artists: vec![(*artist).to_owned()],
                album: None,
                duration_ms: None,
                artwork: None,
                url: None,
            })
            .collect();
        closest(song, tracks).map(|track| format!("{} - {}", track.artists[0], track.title))
    }

    #[test]
    fn prefers_the_plain_original() {
        assert_eq!(
            choose(
                &song("JADE", "Angel Of My Dreams"),
                &[
                    ("JADE", "Angel Of My Dreams 222 (feat. Lara Raj)"),
                    ("Bossa Nova Covers", "Angel Of My Dreams"),
                    ("JADE", "Angel of My Dreams"),
                    ("JADE", "Angel Of My Dreams"),
                ],
            )
            .as_deref(),
            Some("JADE - Angel of My Dreams")
        );
    }

    #[test]
    fn accepts_transliterated_artists_and_uploads_named_after_them() {
        assert_eq!(
            choose(&song("Okean Elzy", "Обійми"), &[("Океан Ельзи", "Зелені очі"), ("Океан Ельзи", "Обійми")]).as_deref(),
            Some("Океан Ельзи - Обійми")
        );
        assert_eq!(
            choose(&song("sma$her", "BAILA LENTO"), &[("Tribal Trap", "sma$her - BAILA LENTO (Slowed)")]).as_deref(),
            Some("Tribal Trap - sma$her - BAILA LENTO (Slowed)")
        );
    }

    #[test]
    fn rejects_other_songs() {
        assert_eq!(choose(&song("Timeflies", "Sweg"), &[("Timeflies", "Undress Rehearsal")]), None);
        assert_eq!(choose(&song("Someone", "Go"), &[("Ne-Yo", "Ready To Go"), ("Someone Else", "Gorgeous")]), None);
    }
}

#[cfg(test)]
mod expiry_tests {
    use super::*;

    fn epoch(time: SystemTime) -> u64 {
        time.duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    #[test]
    fn reads_youtube_and_cloudfront_expiry() {
        assert_eq!(epoch(url_expiry("https://rr1.googlevideo.com/videoplayback?expire=1791448435&itag=140")), 1791448435);

        let policy = r#"{"Statement":[{"Resource":"*","Condition":{"DateLessThan":{"AWS:EpochTime":1791385947}}}]}"#;
        let encoded: String = base64::engine::general_purpose::STANDARD
            .encode(policy)
            .chars()
            .map(|c| match c { '+' => '-', '=' => '_', '/' => '~', other => other })
            .collect();
        let url = format!("https://cf-media.sndcdn.com/a.128.mp3?Policy={encoded}&Signature=x");
        assert_eq!(epoch(url_expiry(&url)), 1791385947);
    }

    #[test]
    fn unknown_urls_get_a_short_lifetime() {
        let expiry = url_expiry("https://example.com/audio.mp3");
        assert!(expiry > SystemTime::now() && expiry <= SystemTime::now() + FALLBACK_LIFETIME);
        assert!(!is_fresh(SystemTime::now() + Duration::from_secs(10)));
    }

    fn sample_track(provider: Provider, id: &str, title: &str, artist: &str, duration_ms: Option<u64>) -> Track {
        Track {
            id: id.into(),
            provider,
            title: title.into(),
            artists: if artist.is_empty() { vec![] } else { vec![artist.into()] },
            album: None,
            duration_ms,
            artwork: None,
            url: None,
        }
    }

    #[test]
    fn builds_track_playlist_query_without_repeating_artist() {
        let normal = sample_track(Provider::Youtube, "1", "Get Lucky", "Daft Punk", None);
        assert_eq!(track_playlist_query(&normal), "Daft Punk Get Lucky");

        let embedded = sample_track(Provider::Soundcloud, "2", "Daft Punk - Get Lucky", "Daft Punk", None);
        assert_eq!(track_playlist_query(&embedded), "Daft Punk - Get Lucky");
    }

    #[test]
    fn verifies_cross_provider_track_match_before_attaching_playlists() {
        let yt = sample_track(Provider::Youtube, "yt1", "Get Lucky", "Daft Punk", Some(248_000));
        let sc_good = sample_track(Provider::Soundcloud, "sc1", "Daft Punk - Get Lucky (Radio Edit)", "Daft Punk", Some(249_000));
        let sc_long = sample_track(Provider::Soundcloud, "sc2", "Get Lucky", "Daft Punk", Some(420_000));
        let sc_other = sample_track(Provider::Soundcloud, "sc3", "Around the World", "Daft Punk", Some(248_000));

        assert!(is_confident_track_match(&yt, &sc_good));
        assert!(!is_confident_track_match(&yt, &sc_long));
        assert!(!is_confident_track_match(&yt, &sc_other));
    }

    #[test]
    fn merges_verified_playlists_ahead_of_search_results_without_duplicates() {
        let mk = |id: &str, verified_track: bool| PlaylistSummary {
            id: id.into(),
            provider: Provider::Soundcloud,
            name: id.into(),
            owner: None,
            artwork: None,
            track_count: Some(10),
            url: None,
            verified_track,
        };
        let merged = merge_playlist_lists(vec![mk("1", true), mk("2", true)], vec![mk("2", false), mk("3", false)], 10);
        let pairs: Vec<(&str, bool)> = merged.iter().map(|p| (p.id.as_str(), p.verified_track)).collect();
        assert_eq!(pairs, vec![("1", true), ("2", true), ("3", false)]);
    }
}
