import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { library } from "$lib/state/library.svelte";
import { nav } from "$lib/state/nav.svelte";
import { search } from "$lib/state/search.svelte";
import { settings } from "$lib/state/settings.svelte";
import type { PlaylistProviderResult, PlaylistSummary, ProviderResult, ReleaseDetails } from "$lib/types";
import { flush, makeTrack, makeTracks } from "../../test/fixtures";
import { invoke } from "../../test/tauri";
import ReleaseView from "./ReleaseView.svelte";
import SearchView from "./SearchView.svelte";
import TrackPlaylistsView from "./TrackPlaylistsView.svelte";

function playlist(provider: "youtube" | "soundcloud", id: string, name: string, verifiedTrack = false): PlaylistSummary {
  return {
    id,
    provider,
    name,
    owner: "Curator",
    artwork: null,
    trackCount: 18,
    url:
      provider === "youtube"
        ? `https://music.youtube.com/playlist?list=${id}`
        : `https://soundcloud.com/curator/sets/${id}`,
    verifiedTrack,
  };
}

beforeEach(() => {
  settings.locale = "en";
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
  library.applySnapshot({ liked: [], recent: [], collections: [] });
  search.setQuery("");
  nav.go({ name: "home" });
});

describe("SearchView playlists", () => {
  it("shows playlists alongside tracks and opens a playlist when clicked", async () => {
    const yt: ProviderResult = {
      tracks: makeTracks(2, "youtube"),
      artists: [],
      playlists: [playlist("youtube", "PL-yt-1", "Night Phonk")],
      error: null,
    };
    const sc: ProviderResult = {
      tracks: makeTracks(1, "soundcloud"),
      artists: [],
      playlists: [playlist("soundcloud", "991", "SoundCloud Night Drive")],
      error: null,
    };
    invoke.mockImplementation(async (command) => {
      if (command === "search_youtube") return yt;
      if (command === "search_soundcloud") return sc;
      return undefined;
    });

    search.setQuery("night");
    search.run();
    await flush();

    render(SearchView);
    expect(screen.getByRole("heading", { name: "Playlists" })).toBeInTheDocument();
    expect(screen.getByText("Night Phonk")).toBeInTheDocument();
    expect(screen.getByText("SoundCloud Night Drive")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("tab", { name: "Playlists" }));
    expect(screen.queryByRole("heading", { name: "Tracks" })).not.toBeInTheDocument();

    await fireEvent.click(screen.getByText("SoundCloud Night Drive"));
    expect(nav.current).toEqual({ name: "release", provider: "soundcloud", id: "991" });
  });
});

describe("TrackPlaylistsView", () => {
  it("shows matching local playlists and online playlists with verified badges", async () => {
    const song = makeTrack(7, "youtube");
    library.applySnapshot({
      liked: [],
      recent: [],
      collections: [
        {
          id: "local-1",
          origin: "user",
          kind: "playlist",
          name: "My Favorites",
          owner: null,
          artwork: null,
          customArtwork: null,
          provider: null,
          source: null,
          createdAt: 1,
          pinned: false,
          tracks: [song],
        },
      ],
    });

    const ytRes: PlaylistProviderResult = {
      playlists: [playlist("youtube", "PL-1", "YTM Song Mix", false)],
      error: null,
    };
    const scRes: PlaylistProviderResult = {
      playlists: [playlist("soundcloud", "555", "SC Exact Match", true)],
      error: null,
    };
    invoke.mockImplementation(async (command) => {
      if (command === "track_playlists_youtube") return ytRes;
      if (command === "track_playlists_soundcloud") return scRes;
      return undefined;
    });

    render(TrackPlaylistsView, { track: song });
    await flush();

    expect(screen.getByText("My Favorites")).toBeInTheDocument();
    expect(screen.getByText("SC Exact Match")).toBeInTheDocument();
    expect(screen.getByText("YTM Song Mix")).toBeInTheDocument();
    expect(screen.getAllByText("Contains track").length).toBeGreaterThanOrEqual(2);

    await fireEvent.click(screen.getByText("SC Exact Match"));
    expect(nav.current).toEqual({ name: "release", provider: "soundcloud", id: "555" });
  });
});

describe("ReleaseView save to library", () => {
  it("saves an opened remote playlist to the library", async () => {
    const details: ReleaseDetails = {
      kind: "playlist",
      name: "Road Mix",
      owner: "DJ",
      artwork: null,
      provider: "soundcloud",
      tracks: makeTracks(2, "soundcloud"),
      url: "https://soundcloud.com/dj/sets/road-mix",
    };
    invoke.mockImplementation(async (command, args) => {
      if (command === "release_tracks") return details;
      if (command === "save_release") {
        const { collection, source } = args as { collection: ReleaseDetails; source: string };
        return {
          id: "saved-1",
          origin: "import",
          kind: collection.kind,
          name: collection.name,
          owner: collection.owner,
          artwork: collection.artwork,
          customArtwork: null,
          provider: collection.provider,
          source,
          createdAt: 1,
          pinned: false,
          tracks: collection.tracks,
        };
      }
      return undefined;
    });

    render(ReleaseView, { provider: "soundcloud", id: "777" });
    await flush();

    await fireEvent.click(screen.getByRole("button", { name: "Save to library" }));
    await flush();

    expect(invoke).toHaveBeenCalledWith("save_release", {
      collection: details,
      source: "https://soundcloud.com/dj/sets/road-mix",
    });
    expect(screen.getByRole("button", { name: "In library" })).toBeInTheDocument();
  });
});
