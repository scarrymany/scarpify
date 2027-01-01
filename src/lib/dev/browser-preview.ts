/**
 * Development-only stand-in for the Rust backend, used when the UI runs in a plain browser
 * (`npm run dev`). It keeps an in-memory library and serves deterministic demo data so layout
 * and animations can be inspected, profiled and screenshotted without Tauri. Tests and the
 * README screenshot script may provide real data through `window.__SCARPIFY_FIXTURE__`.
 * Never bundled into release builds.
 */
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { ArtistPage, LibrarySnapshot, OutputDevice, PlaylistProviderResult, PlaylistSummary, ProviderResult, Recognition, ReleaseDetails, SavedCollection, Track } from "$lib/types";
import { version } from "../../../package.json";

interface Fixture {
  search?: { youtube: Track[]; soundcloud: Track[] };
  imports?: Omit<SavedCollection, "id" | "origin" | "customArtwork" | "source" | "createdAt" | "pinned">[];
  library?: Partial<LibrarySnapshot>;
}

const fixture: Fixture = (window as { __SCARPIFY_FIXTURE__?: Fixture }).__SCARPIFY_FIXTURE__ ?? {};

function demoTrack(n: number): Track {
  const providers = ["youtube", "soundcloud", "spotify"] as const;
  return {
    id: `demo-${n}`,
    provider: providers[n % providers.length],
    title: `Demo track ${n}`,
    artists: [`Artist ${(n % 7) + 1}`],
    album: n % 2 === 0 ? `Album ${(n % 5) + 1}` : null,
    durationMs: 120_000 + ((n * 7919) % 180_000),
    artwork: `https://picsum.photos/seed/scarpify-${n}/300/300`,
    url: null,
  };
}

function demoTracks(count: number, offset = 0): Track[] {
  return Array.from({ length: count }, (_, i) => demoTrack(offset + i + 1));
}

/** Long enough to see the dialog listen. */
const RECOGNITION_MS = 2500;

const key = (track: Track) => `${track.provider}:${track.id}`;
let nextId = 1;

const library: LibrarySnapshot = {
  liked: fixture.library?.liked ?? [],
  recent: fixture.library?.recent ?? [],
  collections: fixture.library?.collections ?? [],
};

const devices: OutputDevice[] = [
  { id: "speakers", name: "Speakers", isDefault: true },
  { id: "headphones", name: "Headphones", isDefault: false },
];

function find(id: string): SavedCollection {
  const collection = library.collections.find((c) => c.id === id);
  if (!collection) throw new Error("playlist not found");
  return collection;
}

function save(collection: Omit<SavedCollection, "id" | "createdAt" | "pinned" | "customArtwork">): SavedCollection {
  const saved: SavedCollection = {
    ...collection,
    id: `preview-${nextId++}`,
    customArtwork: null,
    createdAt: Date.now(),
    pinned: false,
  };
  library.collections = [saved, ...library.collections];
  return saved;
}

function demoPlaylists(provider: "youtube" | "soundcloud", query: string, verified = false): PlaylistSummary[] {
  const label = query.trim() || "Demo";
  return [
    {
      id: `${provider}-playlist-1`,
      provider,
      name: `${label} Mix`,
      owner: provider === "youtube" ? "YouTube Music" : "Demo DJ",
      artwork: `https://picsum.photos/seed/scarpify-pl-${provider}-1/300/300`,
      trackCount: 24,
      url:
        provider === "youtube"
          ? `https://music.youtube.com/playlist?list=${provider}-playlist-1`
          : `https://soundcloud.com/demo/sets/${provider}-playlist-1`,
      verifiedTrack: verified,
    },
    {
      id: `${provider}-playlist-2`,
      provider,
      name: `Best of ${label}`,
      owner: "Community",
      artwork: `https://picsum.photos/seed/scarpify-pl-${provider}-2/300/300`,
      trackCount: 42,
      url:
        provider === "youtube"
          ? `https://music.youtube.com/playlist?list=${provider}-playlist-2`
          : `https://soundcloud.com/demo/sets/${provider}-playlist-2`,
      verifiedTrack: false,
    },
  ];
}

function search(provider: "youtube" | "soundcloud", query: string): ProviderResult {
  const real = fixture.search?.[provider];
  if (real) return { tracks: real, artists: [], playlists: [], error: null };
  const tracks = demoTracks(20, query.length * 3).filter((t) =>
    provider === "soundcloud" ? t.provider === "soundcloud" : t.provider !== "soundcloud",
  );
  return {
    tracks,
    artists: [
      {
        id: `${provider}-artist`,
        provider,
        name: query.trim() || "Demo artist",
        artwork: "https://picsum.photos/seed/scarpify-artist/300/300",
      },
    ],
    playlists: demoPlaylists(provider, query),
    error: null,
  };
}

function trackPlaylists(provider: "youtube" | "soundcloud", track: Track): PlaylistProviderResult {
  return {
    playlists: demoPlaylists(provider, track.title, provider === "soundcloud"),
    error: null,
  };
}

function artistPage(provider: Track["provider"], id: string): ArtistPage {
  const songs = demoTracks(12).map((track) => ({ ...track, provider }));
  return {
    artist: { id, provider, name: "Demo artist", artwork: songs[0]?.artwork ?? null },
    header: songs[0]?.artwork ?? null,
    description: "A short biography used only in the browser preview.",
    popular: songs.slice(0, 5),
    songs,
    releases: [
      { id: "demo-album", name: "Demo album", artwork: songs[1]?.artwork ?? null, kind: "album", year: 2024 },
    ],
    featuring: [],
    similar: [{ id: "demo-similar", provider, name: "Similar artist", artwork: songs[2]?.artwork ?? null }],
  };
}

function releaseDetails(provider: Track["provider"], id: string): ReleaseDetails {
  return {
    kind: id.startsWith("MPREb") ? "album" : "playlist",
    name: id,
    owner: "Demo artist",
    artwork: "https://picsum.photos/seed/scarpify-release/400/400",
    provider,
    tracks: demoTracks(8).map((track) => ({ ...track, provider })),
    url:
      provider === "youtube"
        ? `https://music.youtube.com/playlist?list=${id}`
        : `https://soundcloud.com/demo/sets/${id}`,
  };
}

function playerEvent(payload: object) {
  void emit("player", payload);
}

mockWindows("main");

mockIPC(
  (command, raw) => {
    const args = (raw ?? {}) as Record<string, any>;
    switch (command) {
      case "search_youtube":
        return search("youtube", args.query);
      case "search_soundcloud":
        return search("soundcloud", args.query);
      case "artist_page":
        return artistPage(args.provider, args.id);
      case "release_tracks":
        return releaseDetails(args.provider, args.id);
      case "track_playlists_youtube":
        return trackPlaylists("youtube", args.track as Track);
      case "track_playlists_soundcloud":
        return trackPlaylists("soundcloud", args.track as Track);
      case "save_release": {
        const existing = library.collections.find((c) => c.source === args.source);
        if (existing) return structuredClone(existing);
        const col = args.collection as ReleaseDetails;
        return save({
          origin: "import",
          source: args.source,
          kind: col.kind,
          name: col.name,
          owner: col.owner,
          artwork: col.artwork,
          provider: col.provider,
          tracks: col.tracks,
        });
      }
      case "similar_tracks":
        return demoTracks(8, 40);
      case "import_playlist": {
        const imported = fixture.imports?.shift();
        return save({
          origin: "import",
          source: args.link,
          ...(imported ?? {
            kind: "playlist",
            name: "Demo playlist",
            owner: "SCARPIFY",
            artwork: "https://picsum.photos/seed/scarpify-playlist/400/400",
            provider: "spotify",
            tracks: demoTracks(300),
          }),
        });
      }
      case "recognize_video": {
        const recognition: Recognition = { status: "found", track: demoTrack(7) };
        return new Promise((resolve) => setTimeout(() => resolve(recognition), RECOGNITION_MS));
      }
      case "play":
        setTimeout(() => playerEvent({ kind: "playing", positionMs: 0 }), 120);
        return null;
      case "resume":
        playerEvent({ kind: "playing", positionMs: 0 });
        return null;
      case "pause":
        playerEvent({ kind: "paused", positionMs: 0 });
        return null;
      case "audio_devices":
        return devices;
      case "library_snapshot":
      case "library_import_legacy":
        return structuredClone(library);
      case "library_set_liked": {
        const track = args.track as Track;
        library.liked = library.liked.filter((t) => key(t) !== key(track));
        if (args.liked) library.liked.unshift(track);
        return null;
      }
      case "library_move_liked": {
        const [moved] = library.liked.splice(args.from, 1);
        library.liked.splice(args.to, 0, moved);
        return null;
      }
      case "library_mark_played": {
        const track = args.track as Track;
        library.recent = [track, ...library.recent.filter((t) => key(t) !== key(track))].slice(0, 24);
        return null;
      }
      case "playlist_create":
        return save({ origin: "user", kind: "playlist", name: args.name, owner: null, artwork: null, provider: null, source: null, tracks: [] });
      case "playlist_rename":
        find(args.id).name = args.name;
        return null;
      case "playlist_add_tracks": {
        const playlist = find(args.id);
        const present = new Set(playlist.tracks.map(key));
        playlist.tracks.push(...(args.tracks as Track[]).filter((t) => !present.has(key(t))));
        return structuredClone(playlist);
      }
      case "playlist_remove_track": {
        const playlist = find(args.id);
        playlist.tracks = playlist.tracks.filter((t) => key(t) !== key(args.track as Track));
        return structuredClone(playlist);
      }
      case "playlist_move_track": {
        const playlist = find(args.id);
        const [moved] = playlist.tracks.splice(args.from, 1);
        playlist.tracks.splice(args.to, 0, moved);
        return structuredClone(playlist);
      }
      case "collection_set_cover":
        find(args.id).customArtwork = args.cover;
        return null;
      case "collection_set_pinned":
        find(args.id).pinned = args.pinned;
        return null;
      case "collection_delete":
        library.collections = library.collections.filter((c) => c.id !== args.id);
        return null;
      case "collections_reorder": {
        const order = args.ids as string[];
        library.collections.sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id));
        return null;
      }
      case "handoff_phone_stop":
        return null;
      case "lyrics_for":
        return {
          synced: "[00:01.00] Line one\n[00:08.00] Line two\n[00:21.00]\n[00:36.00] Line three\n",
          plain: "Line one\nLine two\nLine three",
          instrumental: false,
        };
      case "handoff_phone_start":
        return { code: "042817", expiresAtMs: Date.now() + 90_000 };
      case "handoff_phone_receive":
        return {
          queue: [demoTrack(1)],
          index: 0,
          positionMs: 1000,
          status: "paused",
          repeat: "off",
          shuffle: false,
          includesLibrary: true,
          library: structuredClone(library),
        };
      case "library_merge":
        return args.snapshot ? structuredClone(args.snapshot) : null;
      case "plugin:app|version":
        return version;
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);
