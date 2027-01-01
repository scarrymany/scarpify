export type Provider = "youtube" | "soundcloud" | "spotify";

export interface Track {
  id: string;
  provider: Provider;
  title: string;
  artists: string[];
  album: string | null;
  durationMs: number | null;
  artwork: string | null;
  url: string | null;
}

export type CollectionKind = "playlist" | "album";

/** `import`: brought in by link, read-only. `user`: made and edited in SCARPIFY. */
export type CollectionOrigin = "import" | "user";

export interface SavedCollection {
  id: string;
  origin: CollectionOrigin;
  kind: CollectionKind;
  name: string;
  owner: string | null;
  artwork: string | null;
  /** Cover picked by the user; shown instead of `artwork`. */
  customArtwork: string | null;
  provider: Provider | null;
  source: string | null;
  createdAt: number;
  pinned: boolean;
  tracks: Track[];
}

export interface LibrarySnapshot {
  liked: Track[];
  recent: Track[];
  collections: SavedCollection[];
}

export interface OutputDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface Artist {
  id: string;
  provider: Provider;
  name: string;
  artwork: string | null;
}

export interface ReleaseRef {
  id: string;
  name: string;
  artwork: string | null;
  /** `album`, `ep`, `single` or `playlist`. */
  kind: string;
  year: number | null;
}

export interface ArtistPage {
  artist: Artist;
  header: string | null;
  description: string | null;
  popular: Track[];
  songs: Track[];
  releases: ReleaseRef[];
  featuring: ReleaseRef[];
  similar: Artist[];
}

/** A playlist returned by search or track-playlist lookup. Opening it loads its tracks. */
export interface PlaylistSummary {
  id: string;
  provider: Provider;
  name: string;
  owner: string | null;
  artwork: string | null;
  trackCount: number | null;
  url: string | null;
  /** True when the source explicitly confirmed the playlist contains the queried track. */
  verifiedTrack?: boolean;
}

/** A release opened from an artist page or search. It is not saved to the library. */
export interface ReleaseDetails {
  kind: CollectionKind;
  name: string;
  owner: string | null;
  artwork: string | null;
  provider: Provider;
  tracks: Track[];
  url?: string | null;
}

export interface ProviderResult {
  tracks: Track[];
  artists?: Artist[];
  playlists?: PlaylistSummary[];
  error: string | null;
}

export interface PlaylistProviderResult {
  playlists: PlaylistSummary[];
  error: string | null;
}

export type RepeatMode = "off" | "all" | "one";

/** What the desktop app hands to a phone: the queue and where playback was. */
export interface PlaybackTransfer {
  queue: Track[];
  index: number;
  positionMs: number;
  status: "playing" | "paused";
  repeat: RepeatMode;
  shuffle: boolean;
}

/** What came of listening to a video for its music. */
export type Recognition =
  | { status: "found"; track: Track }
  /** Named, but neither YouTube Music nor SoundCloud has it. */
  | { status: "notPlayable"; title: string; artist: string }
  | { status: "unknown" | "unavailable" | "throttled" };

export type PlayerEvent =
  | { kind: "playing"; positionMs: number }
  | { kind: "paused"; positionMs: number }
  | { kind: "progress"; positionMs: number }
  | { kind: "ended" }
  | { kind: "stopped" }
  | { kind: "error"; message: string };

export function trackKey(track: Track): string {
  return `${track.provider}:${track.id}`;
}
