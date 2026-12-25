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
    pub error: Option<String>,
}

impl From<Result<Vec<Track>, crate::error::Error>> for ProviderResult {
    fn from(result: Result<Vec<Track>, crate::error::Error>) -> Self {
        match result {
            Ok(tracks) => Self { tracks, error: None },
            Err(err) => Self {
                tracks: Vec::new(),
                error: Some(err.to_string()),
            },
        }
    }
}
