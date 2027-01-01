use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Youtube,
    Soundcloud,
    Spotify,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    /// Provider-specific identifier: YouTube video id, SoundCloud track id or Spotify URI.
    pub id: String,
    pub provider: Provider,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub artwork: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionKind {
    #[default]
    Playlist,
    Album,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    /// Missing in collections saved by early builds, which were all playlists.
    #[serde(default)]
    pub kind: CollectionKind,
    pub name: String,
    pub owner: Option<String>,
    pub artwork: Option<String>,
    pub provider: Provider,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub url: Option<String>,
}

/// A performer found by search or listed as similar on an artist page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    pub provider: Provider,
    pub name: String,
    pub artwork: Option<String>,
}

/// An album, EP, single or playlist on an artist page. Opening it loads the tracks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRef {
    pub id: String,
    pub name: String,
    pub artwork: Option<String>,
    /// `album`, `ep`, `single` or `playlist`.
    pub kind: String,
    pub year: Option<u16>,
}

/// One artist page. Counts that the source does not publish are left empty.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    pub artist: Artist,
    pub header: Option<String>,
    pub description: Option<String>,
    pub popular: Vec<Track>,
    pub songs: Vec<Track>,
    pub releases: Vec<ReleaseRef>,
    pub featuring: Vec<ReleaseRef>,
    pub similar: Vec<Artist>,
}

/// A playlist returned by search or track-playlist lookup. Opening it loads its tracks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistSummary {
    pub id: String,
    pub provider: Provider,
    pub name: String,
    pub owner: Option<String>,
    pub artwork: Option<String>,
    pub track_count: Option<u64>,
    pub url: Option<String>,
    /// True when the source explicitly confirmed the playlist contains the queried track.
    #[serde(default)]
    pub verified_track: bool,
}

/// What came of listening to a video. The window explains each outcome in its own language,
/// so only unexpected failures are errors.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Recognition {
    Found { track: Track },
    /// Recognized, but neither YouTube Music nor SoundCloud has it.
    NotPlayable { title: String, artist: String },
    Unknown,
    /// The video is private, deleted or shown only after signing in.
    Unavailable,
    /// A service asked to slow down.
    Throttled,
}

/// Each provider is searched separately so a slow or failing service never holds back the other.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResult {
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub playlists: Vec<PlaylistSummary>,
    pub error: Option<String>,
}

/// Playlists found for a single track, reported per provider just like search.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistProviderResult {
    pub playlists: Vec<PlaylistSummary>,
    pub error: Option<String>,
}

impl From<Result<Vec<Track>, crate::error::Error>> for ProviderResult {
    fn from(result: Result<Vec<Track>, crate::error::Error>) -> Self {
        match result {
            Ok(tracks) => Self { tracks, artists: Vec::new(), playlists: Vec::new(), error: None },
            Err(err) => Self {
                tracks: Vec::new(),
                artists: Vec::new(),
                playlists: Vec::new(),
                error: Some(err.to_string()),
            },
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub artwork: Option<String>,
    pub url: Option<String>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
}

