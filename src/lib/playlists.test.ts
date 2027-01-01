import { describe, expect, it } from "vitest";
import {
  findLocalPlaylistsForTrack,
  matchLocalPlaylists,
  mergeOnlinePlaylists,
  releaseSourceUrl,
  sameTrackContent,
} from "./playlists";
import type { PlaylistSummary, SavedCollection, Track } from "./types";

function track(overrides: Partial<Track> = {}): Track {
  return {
    id: "yt-1",
    provider: "youtube",
    title: "Get Lucky",
    artists: ["Daft Punk"],
    album: "Random Access Memories",
    durationMs: 248_000,
    artwork: null,
    url: null,
    ...overrides,
  };
}

function collection(id: string, name: string, tracks: Track[], owner: string | null = null): SavedCollection {
  return {
    id,
    origin: "user",
    kind: "playlist",
    name,
    owner,
    artwork: null,
    customArtwork: null,
    provider: null,
    source: null,
    createdAt: 1,
    pinned: false,
    tracks,
  };
}

function summary(
  provider: "youtube" | "soundcloud",
  id: string,
  verifiedTrack = false,
): PlaylistSummary {
  return {
    id,
    provider,
    name: `Playlist ${id}`,
    owner: "Curator",
    artwork: null,
    trackCount: 12,
    url: null,
    verifiedTrack,
  };
}

describe("playlists helpers", () => {
  it("matches identical tracks across providers by normalized title, artist and duration", () => {
    const yt = track({ id: "v1", provider: "youtube", title: "Get Lucky", artists: ["Daft Punk"], durationMs: 248_000 });
    const sc = track({ id: "99", provider: "soundcloud", title: "get lucky!", artists: ["Daft Punk feat. Pharrell"], durationMs: 252_000 });
    const live = track({ id: "100", provider: "soundcloud", title: "Get Lucky", artists: ["Daft Punk"], durationMs: 420_000 });

    expect(sameTrackContent(yt, sc)).toBe(true);
    expect(sameTrackContent(yt, live)).toBe(false);
  });

  it("finds saved playlists containing a track", () => {
    const target = track();
    const collections = [
      collection("a", "Night Drive", [track({ id: "sc-7", provider: "soundcloud" })]),
      collection("b", "Workout", [track({ id: "other", title: "Harder Better", artists: ["Daft Punk"] })]),
    ];

    expect(findLocalPlaylistsForTrack(collections, target).map((c) => c.id)).toEqual(["a"]);
  });

  it("matches local playlists by name first and by contained track second", () => {
    const collections = [
      collection("by-track", "Summer Mix", [track({ title: "Get Lucky", artists: ["Daft Punk"] })]),
      collection("by-name", "Daft Punk Classics", []),
      collection("unrelated", "Jazz", [track({ id: "j1", title: "So What", artists: ["Miles Davis"] })]),
    ];

    expect(matchLocalPlaylists(collections, "daft punk").map((c) => c.id)).toEqual(["by-name", "by-track"]);
    expect(matchLocalPlaylists(collections, "get lucky").map((c) => c.id)).toEqual(["by-track"]);
  });

  it("interleaves, deduplicates and puts verified track matches first", () => {
    const yt = [summary("youtube", "1", false), summary("youtube", "2", false)];
    const sc = [summary("soundcloud", "a", false), summary("soundcloud", "b", true), summary("soundcloud", "a", false)];

    expect(mergeOnlinePlaylists(yt, sc).map((p) => `${p.provider}:${p.id}`)).toEqual([
      "soundcloud:b",
      "youtube:1",
      "soundcloud:a",
      "youtube:2",
    ]);
  });

  it("builds canonical source URLs for YouTube albums, playlists and SoundCloud", () => {
    expect(releaseSourceUrl("youtube", "PL123")).toBe("https://music.youtube.com/playlist?list=PL123");
    expect(releaseSourceUrl("youtube", "MPREb_abc")).toBe("https://music.youtube.com/browse/MPREb_abc");
    expect(releaseSourceUrl("soundcloud", "42", "https://soundcloud.com/u/sets/x")).toBe("https://soundcloud.com/u/sets/x");
    expect(releaseSourceUrl("soundcloud", "42")).toBe("https://soundcloud.com/playlists/42");
  });
});
