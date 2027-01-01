import { trackKey, type PlaylistSummary, type Provider, type SavedCollection, type Track } from "./types";

const DURATION_TOLERANCE_MS = 15_000;

export function normalizeText(value: string): string {
  return value
    .toLocaleLowerCase()
    .normalize("NFKD")
    .replace(/\p{M}+/gu, "")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

function tokenize(value: string): string[] {
  const normalized = normalizeText(value);
  return normalized === "" ? [] : normalized.split(" ");
}

function matchesAllTokens(haystack: string, tokens: string[]): boolean {
  if (tokens.length === 0) return false;
  const normalized = normalizeText(haystack);
  return tokens.every((token) => normalized.includes(token));
}

function artistsOverlap(a: string[], b: string[]): boolean {
  if (a.length === 0 || b.length === 0) return true;
  const normA = a.map(normalizeText).filter(Boolean);
  const normB = b.map(normalizeText).filter(Boolean);
  if (normA.length === 0 || normB.length === 0) return true;
  return normA.some((left) => normB.some((right) => left === right || left.includes(right) || right.includes(left)));
}

/** Matches either the exact provider+id key or the same song across providers. */
export function sameTrackContent(a: Track, b: Track): boolean {
  if (trackKey(a) === trackKey(b)) return true;
  const titleA = normalizeText(a.title);
  const titleB = normalizeText(b.title);
  if (!titleA || titleA !== titleB) return false;
  if (!artistsOverlap(a.artists, b.artists)) return false;
  if (a.durationMs !== null && b.durationMs !== null && Math.abs(a.durationMs - b.durationMs) > DURATION_TOLERANCE_MS) {
    return false;
  }
  return true;
}

/** Saved playlists in the user's library that contain `track`. */
export function findLocalPlaylistsForTrack(collections: SavedCollection[], track: Track): SavedCollection[] {
  return collections.filter((collection) => collection.tracks.some((item) => sameTrackContent(item, track)));
}

/**
 * Saved playlists matching a search query either by name/owner or because one of their tracks
 * matches the query. Direct name matches are listed before track-content matches.
 */
export function matchLocalPlaylists(collections: SavedCollection[], query: string): SavedCollection[] {
  const tokens = tokenize(query);
  if (tokens.length === 0) return [];
  const byName: SavedCollection[] = [];
  const byTrack: SavedCollection[] = [];
  for (const collection of collections) {
    const meta = `${collection.name} ${collection.owner ?? ""}`;
    if (matchesAllTokens(meta, tokens)) {
      byName.push(collection);
    } else if (collection.tracks.some((track) => matchesAllTokens(`${track.title} ${track.artists.join(" ")}`, tokens))) {
      byTrack.push(collection);
    }
  }
  return [...byName, ...byTrack];
}

/** Interleaves two provider playlist lists, deduplicates by provider+id, and lifts verified matches first. */
export function mergeOnlinePlaylists(a: PlaylistSummary[], b: PlaylistSummary[]): PlaylistSummary[] {
  const interleaved: PlaylistSummary[] = [];
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if (i < a.length) interleaved.push(a[i]);
    if (i < b.length) interleaved.push(b[i]);
  }
  const seen = new Set<string>();
  const unique: PlaylistSummary[] = [];
  for (const item of interleaved) {
    const key = `${item.provider}:${item.id}`;
    if (seen.has(key)) continue;
    seen.add(key);
    unique.push(item);
  }
  return [...unique.filter((item) => item.verifiedTrack), ...unique.filter((item) => !item.verifiedTrack)];
}

/** Canonical link used as SQLite `source` key when saving an opened remote playlist or album. */
export function releaseSourceUrl(provider: Provider, id: string, url?: string | null): string {
  const trimmed = url?.trim();
  if (trimmed) return trimmed;
  if (provider === "youtube") {
    return id.startsWith("MPREb")
      ? `https://music.youtube.com/browse/${id}`
      : `https://music.youtube.com/playlist?list=${id}`;
  }
  if (provider === "soundcloud") {
    return `https://soundcloud.com/playlists/${id}`;
  }
  return `spotify:playlist:${id}`;
}
