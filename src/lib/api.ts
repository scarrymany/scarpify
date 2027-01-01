import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ArtistPage, LibrarySnapshot, OutputDevice, PlaybackTransfer, PlayerEvent, PlaylistProviderResult, Provider, ProviderResult, Recognition, ReleaseDetails, SavedCollection, Track } from "./types";

const PLAYER_EVENT = "player";
const TRAY_TOGGLE_EVENT = "tray-toggle";
const MEDIA_CONTROL_EVENT = "media-control";

export const api = {
  searchYoutube: (query: string) => invoke<ProviderResult>("search_youtube", { query }),
  searchSoundcloud: (query: string) => invoke<ProviderResult>("search_soundcloud", { query }),
  artistPage: (provider: Provider, id: string) => invoke<ArtistPage>("artist_page", { provider, id }),
  releaseTracks: (provider: Provider, id: string) => invoke<ReleaseDetails>("release_tracks", { provider, id }),
  trackPlaylistsYoutube: (track: Track) => invoke<PlaylistProviderResult>("track_playlists_youtube", { track }),
  trackPlaylistsSoundcloud: (track: Track) => invoke<PlaylistProviderResult>("track_playlists_soundcloud", { track }),
  saveRelease: (collection: ReleaseDetails, source: string) => invoke<SavedCollection>("save_release", { collection, source }),
  similarTracks: (track: Track) => invoke<Track[]>("similar_tracks", { track }),
  importPlaylist: (link: string) => invoke<SavedCollection>("import_playlist", { link }),
  recognizeVideo: (link: string) => invoke<Recognition>("recognize_video", { link }),
  prefetch: (track: Track) => invoke<void>("prefetch", { track }),
  play: (track: Track) => invoke<void>("play", { track }),
  pause: () => invoke<void>("pause"),
  resume: () => invoke<void>("resume"),
  stop: () => invoke<void>("stop"),
  seek: (positionMs: number) => invoke<void>("seek", { positionMs: Math.round(positionMs) }),
  setVolume: (volume: number) => invoke<void>("set_volume", { volume }),
  audioDevices: () => invoke<OutputDevice[]>("audio_devices"),
  setAudioDevice: (device: string | null) => invoke<void>("set_audio_device", { device }),
  updatePresence: (nowPlaying: NowPlaying | null) => invoke<void>("update_presence", { nowPlaying }),
  updateMediaSession: (state: MediaSessionState | null) => invoke<void>("update_media_session", { state }),
  setPresenceEnabled: (enabled: boolean) => invoke<void>("set_presence_enabled", { enabled }),
  /** `false` when no Windows Terminal is available yet; see `installTerminal`. */
  openTerminalMode: (prefs: TerminalPrefs) => invoke<boolean>("open_terminal_mode", { prefs }),
  installTerminal: () => invoke<void>("install_terminal"),
  terminalHandoff: () => invoke<TerminalPrefs | null>("terminal_handoff"),
  syncTerminalPrefs: (prefs: TerminalPrefs) => invoke<void>("sync_terminal_prefs", { prefs }),

  librarySnapshot: () => invoke<LibrarySnapshot>("library_snapshot"),
  libraryImportLegacy: (legacy: object) => invoke<LibrarySnapshot>("library_import_legacy", { legacy }),
  setLiked: (track: Track, liked: boolean) => invoke<void>("library_set_liked", { track, liked }),
  moveLiked: (from: number, to: number) => invoke<void>("library_move_liked", { from, to }),
  markPlayed: (track: Track) => invoke<void>("library_mark_played", { track }),
  createPlaylist: (name: string) => invoke<SavedCollection>("playlist_create", { name }),
  renamePlaylist: (id: string, name: string) => invoke<void>("playlist_rename", { id, name }),
  addToPlaylist: (id: string, tracks: Track[]) => invoke<SavedCollection>("playlist_add_tracks", { id, tracks }),
  removeFromPlaylist: (id: string, track: Track) => invoke<SavedCollection>("playlist_remove_track", { id, track }),
  moveInPlaylist: (id: string, from: number, to: number) =>
    invoke<SavedCollection>("playlist_move_track", { id, from, to }),
  setCover: (id: string, cover: string | null) => invoke<void>("collection_set_cover", { id, cover }),
  setPinned: (id: string, pinned: boolean) => invoke<void>("collection_set_pinned", { id, pinned }),
  deleteCollection: (id: string) => invoke<void>("collection_delete", { id }),
  reorderCollections: (ids: string[]) => invoke<void>("collections_reorder", { ids }),
  libraryMerge: (snapshot: LibrarySnapshot) => invoke<LibrarySnapshot>("library_merge", { snapshot }),
  lyricsFor: (track: Track) => invoke<LyricsPayload>("lyrics_for", { track }),
  handoffPhoneStart: (playback: PlaybackTransfer) => invoke<PhoneCode>("handoff_phone_start", { playback }),
  handoffPhoneStop: () => invoke<void>("handoff_phone_stop"),
  handoffPhoneReceive: (code: string) => invoke<PhoneTransfer>("handoff_phone_receive", { code }),
  syncMediaSession: (session: { liked: boolean; repeat: string; shuffle: boolean; artwork: string | null }) =>
    invoke<void>("sync_media_session", session),
};

export interface LyricsPayload {
  synced: string | null;
  plain: string | null;
  instrumental: boolean;
}

export interface PhoneCode {
  code: string;
  expiresAtMs: number;
}

/** Playback fields are top-level; the library is optional. */
export interface PhoneTransfer extends PlaybackTransfer {
  includesLibrary?: boolean;
  library?: LibrarySnapshot;
}

/** Settings shared with the terminal mode, which cannot read the webview's storage. */
export interface TerminalPrefs {
  locale: string;
  theme: "dark" | "light" | "system";
  /** Accent id, e.g. "ember". */
  accent: string;
  animations: boolean;
  volume: number;
  muted: boolean;
  audioDevice: string | null;
  discordPresence: boolean;
  closeToTray: boolean;
}

/** What Discord shows under "Listening to SCARPIFY". */
export interface NowPlaying {
  title: string;
  artists: string[];
  album: string | null;
  artwork: string | null;
  url: string | null;
  positionMs: number;
  durationMs: number | null;
}

/** The Windows media session, read by the media flyout and overlays such as SCARP ISLAND. */
export interface MediaSessionState {
  title: string;
  artists: string[];
  album: string | null;
  artwork: string | null;
  durationMs: number | null;
  positionMs: number;
  playing: boolean;
}

/** A button pressed in the Windows media session: media keys, the flyout or an overlay. */
export type MediaControl =
  | { action: "play" | "pause" | "toggle" | "next" | "previous" }
  | { action: "seek"; positionMs: number }
  | { action: "seekBy"; offsetMs: number };

export function onMediaControl(handler: (control: MediaControl) => void): Promise<UnlistenFn> {
  return listen<MediaControl>(MEDIA_CONTROL_EVENT, (event) => handler(event.payload));
}

/** "Play / Pause" picked in the tray icon's menu. */
export function onTrayToggle(handler: () => void): Promise<UnlistenFn> {
  return listen(TRAY_TOGGLE_EVENT, handler);
}

export function onPlayerEvent(handler: (event: PlayerEvent) => void): Promise<UnlistenFn> {
  return listen<PlayerEvent>(PLAYER_EVENT, (event) => handler(event.payload));
}

/** Tauri rejects with the serialized Rust error, which is a plain string. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
