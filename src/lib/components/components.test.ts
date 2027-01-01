import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { nav } from "$lib/state/nav.svelte";
import { search } from "$lib/state/search.svelte";
import { settings } from "$lib/state/settings.svelte";
import type { Recognition } from "$lib/types";
import { flush, makeCollection, makeTrack, makeTracks } from "../../test/fixtures";
import { invoke } from "../../test/tauri";
import { library } from "$lib/state/library.svelte";
import ImportDialog from "./ImportDialog.svelte";
import LikeButton from "./LikeButton.svelte";
import ContextMenu from "./ContextMenu.svelte";
import { menu } from "$lib/state/menu.svelte";
import PlayPauseIcon from "./PlayPauseIcon.svelte";
import ProviderBadge from "./ProviderBadge.svelte";
import ShazamDialog from "./ShazamDialog.svelte";
import Sidebar from "./Sidebar.svelte";
import Slider from "./Slider.svelte";
import TrackList from "./TrackList.svelte";

beforeEach(() => {
  settings.locale = "en";
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

async function typeLink(link: string) {
  await fireEvent.input(screen.getByRole("textbox"), { target: { value: link } });
}

describe("ProviderBadge", () => {
  it("names the service the track comes from", () => {
    render(ProviderBadge, { provider: "soundcloud" });
    expect(screen.getByText("SoundCloud")).toBeInTheDocument();
  });

  it("explains that Spotify tracks play through YouTube Music", () => {
    const { container } = render(ProviderBadge, { provider: "spotify" });
    expect(container.querySelector(".badge")).toHaveAttribute(
      "title",
      "Spotify. Matched on YouTube Music",
    );
  });

  it("follows the interface language", async () => {
    render(ProviderBadge, { provider: "youtube", variant: "icon" });
    expect(screen.getByText("YouTube Music")).toHaveClass("sr-only");
  });
});

describe("TrackList", () => {
  it("shows every track with its provider under it", () => {
    const tracks = [makeTrack(1, "youtube"), makeTrack(2, "soundcloud"), makeTrack(3, "spotify")];
    render(TrackList, { tracks });

    const rows = screen.getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("Track 1");
    expect(rows[0]).toHaveTextContent("YouTube Music");
    expect(rows[1]).toHaveTextContent("SoundCloud");
    expect(rows[2]).toHaveTextContent("Spotify");
  });

  it("plays the double-clicked row", async () => {
    const tracks = makeTracks(3);
    render(TrackList, { tracks });
    await fireEvent.dblClick(screen.getAllByRole("listitem")[2]);
    expect(invoke).toHaveBeenCalledWith("play", { track: tracks[2] });
  });

  it("toggles the like state of a row", async () => {
    render(TrackList, { tracks: [makeTrack(42)] });
    const like = screen.getByRole("button", { name: "Save to Liked tracks" });
    await fireEvent.click(like);
    expect(screen.getByRole("button", { name: "Remove from Liked tracks" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});

describe("PlayPauseIcon", () => {
  function shapes(container: HTMLElement): string[] {
    return [...container.querySelectorAll("path")].map((p) => p.style.getPropertyValue("d"));
  }

  it("morphs between two shapes with matching point counts", async () => {
    const { container, rerender } = render(PlayPauseIcon, { playing: false });
    const play = shapes(container);
    const attributes = () => [...container.querySelectorAll("path")].map((p) => p.getAttribute("d"));
    const fallbackPlay = attributes();
    expect(fallbackPlay.every((d) => d?.startsWith("M"))).toBe(true);
    await rerender({ playing: true });
    const pause = shapes(container);
    expect(attributes()).not.toEqual(fallbackPlay);
    expect(attributes().every((d) => d?.startsWith("M"))).toBe(true);

    expect(play).toHaveLength(2);
    expect(pause).not.toEqual(play);
    const points = (d: string) => d.match(/[ML]/g)?.length;
    expect(pause.map(points)).toEqual(play.map(points));
  });
});

describe("Slider", () => {
  const ratio = (container: HTMLElement) =>
    (container.querySelector(".slider") as HTMLElement).style.getPropertyValue("--ratio");

  it("never paints a full bar from an invalid position", () => {
    const { container } = render(Slider, { value: Number.NaN, max: 1000, label: "Seek", oncommit: () => {} });
    expect(ratio(container)).toBe("0");
  });

  it("clamps and reflects progress", () => {
    const { container } = render(Slider, { value: 250, max: 1000, label: "Seek", oncommit: () => {} });
    expect(ratio(container)).toBe("0.25");
  });

  it("steps with the keyboard", async () => {
    let committed = -1;
    render(Slider, { value: 500, max: 1000, step: 100, label: "Seek", oncommit: (v: number) => (committed = v) });
    await fireEvent.keyDown(screen.getByRole("slider"), { key: "ArrowRight" });
    expect(committed).toBe(600);
  });
});

describe("ImportDialog", () => {
  it("recognizes the service from the link while typing", async () => {
    const { container } = render(ImportDialog, { onclose: () => {} });
    await typeLink("https://soundcloud.com/dabbackwood/sets/crests");
    const dimmed = [...container.querySelectorAll(".provider.dimmed")].map((el) => el.textContent?.trim());
    expect(dimmed).toEqual(["Spotify", "YouTube Music"]);
  });

  it("rejects unsupported links without calling the backend", async () => {
    render(ImportDialog, { onclose: () => {} });
    await typeLink("https://example.com/playlist/1");
    await fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(screen.getByText(/Paste a link to a playlist or album/)).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("import_playlist", expect.anything());
  });

  it("imports a supported link and closes", async () => {
    let closed = false;
    invoke.mockImplementation(async (command) =>
      command === "import_playlist"
        ? { kind: "album", name: "Crests", owner: null, artwork: null, provider: "soundcloud", tracks: [] }
        : undefined,
    );
    render(ImportDialog, { onclose: () => (closed = true) });
    await typeLink("https://soundcloud.com/dabbackwood/sets/crests");
    await fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("import_playlist", { link: "https://soundcloud.com/dabbackwood/sets/crests" });
    expect(closed).toBe(true);
  });
});

describe("ShazamDialog", () => {
  /** Submits a link to a video that the backend answers with `recognition`. */
  async function recognize(recognition: Recognition, answers: Record<string, unknown> = {}) {
    invoke.mockImplementation(async (command) => ({ recognize_video: recognition, ...answers })[command]);
    const onclose = vi.fn();
    render(ShazamDialog, { onclose });
    await typeLink("https://vt.tiktok.com/ZSpmQHBdV/");
    await fireEvent.click(screen.getByRole("button", { name: "Find the song" }));
    await flush();
    return onclose;
  }

  it.each([
    ["https://www.tiktok.com/@user/video/7722545071563820319", "TikTok"],
    ["vt.tiktok.com/ZSpmQHBdV", "TikTok"],
    ["https://www.instagram.com/reel/CDUMkliABpa/?igsh=1", "Instagram"],
    ["https://www.instagram.com/some.user/reel/CDUMkliABpa/", "Instagram"],
    ["https://www.instagram.com/share/BAXNIc1oYv", "Instagram"],
    ["https://youtube.com/shorts/1Z7CrCuWfE8?si=1", "YouTube Shorts"],
    ["https://youtu.be/dQw4w9WgXcQ", "YouTube Shorts"],
  ])("recognizes the service of %s while typing", async (link, service) => {
    const { container } = render(ShazamDialog, { onclose: () => {} });
    await typeLink(link);
    const active = [...container.querySelectorAll(".service:not(.dimmed)")].map((el) => el.textContent?.trim());
    expect(active).toEqual([service]);
  });

  it("rejects links without a video without calling the backend", async () => {
    render(ShazamDialog, { onclose: () => {} });
    await typeLink("https://www.instagram.com/some.user/");
    await fireEvent.click(screen.getByRole("button", { name: "Find the song" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Paste a link to a video");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("adds the found song to the chosen playlist and closes", async () => {
    const track = makeTrack(90);
    library.collections = [
      makeCollection("Road trip"),
      makeCollection("Already there", { tracks: [track] }),
      makeCollection("Read-only", { origin: "import" }),
    ];
    const onclose = await recognize({ status: "found", track });
    expect(screen.getByRole("dialog", { name: "Track 90" })).toHaveFocus();
    expect(screen.getByRole("button", { name: "Already there" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Read-only" })).toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "Road trip" }));
    expect(invoke).toHaveBeenCalledWith("playlist_add_tracks", { id: "Road trip", tracks: [track] });
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("adds the found song to a new playlist", async () => {
    const track = makeTrack(91);
    const onclose = await recognize({ status: "found", track }, { playlist_create: makeCollection("fresh") });
    await fireEvent.click(screen.getByRole("button", { name: "New playlist" }));
    await flush();
    expect(invoke).toHaveBeenCalledWith("playlist_add_tracks", { id: "fresh", tracks: [track] });
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("saves the found song to liked tracks", async () => {
    const track = makeTrack(92);
    const onclose = await recognize({ status: "found", track });
    await fireEvent.click(screen.getByRole("button", { name: "Liked tracks" }));
    expect(library.isLiked(track)).toBe(true);
    expect(onclose).toHaveBeenCalledOnce();
  });

  it.each([
    ["unknown", "No song was recognized"],
    ["unavailable", "This video does not open"],
    ["throttled", "Too many requests"],
  ] as const)("explains the answer %s and waits for another link", async (status, message) => {
    const onclose = await recognize({ status });
    expect(screen.getByRole("alert")).toHaveTextContent(message);
    expect(screen.getByRole("textbox")).toBeEnabled();
    expect(onclose).not.toHaveBeenCalled();
  });

  it("offers to search for a song that cannot be played", async () => {
    const onclose = await recognize({ status: "notPlayable", title: "Sweg", artist: "Timeflies" });
    await fireEvent.click(screen.getByRole("button", { name: "Search manually" }));
    expect(search.query).toBe("Timeflies Sweg");
    expect(nav.current).toEqual({ name: "search" });
    expect(onclose).toHaveBeenCalledOnce();
    search.setQuery("");
  });
});

describe("Sidebar", () => {
  it("opens Shazam with the button right above the settings", async () => {
    const onshazam = vi.fn();
    render(Sidebar, { onimport: () => {}, onshazam });
    const button = screen.getByRole("button", { name: "Shazam" });
    expect(button.nextElementSibling).toHaveTextContent("Settings");
    await fireEvent.click(button);
    expect(onshazam).toHaveBeenCalledOnce();
  });
});

describe("LikeButton", () => {
  it("bounces only when clicked, never when an already liked track renders", async () => {
    const track = makeTrack(77);
    if (!library.isLiked(track)) library.toggleLike(track);

    const { container } = render(LikeButton, { track });
    const heart = container.querySelector(".heart") as HTMLElement;
    expect(heart.dataset.bounce).toBeUndefined();

    await fireEvent.click(screen.getByRole("button", { name: "Remove from Liked tracks" }));
    expect(heart.dataset.bounce).toBe("unlike");
    expect(library.isLiked(track)).toBe(false);

    await fireEvent.animationEnd(heart);
    await fireEvent.click(screen.getByRole("button", { name: "Save to Liked tracks" }));
    expect(heart.dataset.bounce).toBe("like");
    expect(screen.getByRole("button", { name: "Remove from Liked tracks" })).toHaveClass("liked");
  });
});

describe("ContextMenu", () => {
  it("runs the chosen action, opens submenus on hover and closes", async () => {
    let ran = "";
    render(ContextMenu);
    menu.show(new MouseEvent("contextmenu", { clientX: 10, clientY: 10 }), [
      { label: "Add to queue", action: () => (ran = "queue") },
      { label: "Add to playlist", submenu: [{ label: "Road trip", action: () => (ran = "road trip") }] },
    ]);
    await flush();

    await fireEvent.pointerEnter(screen.getByText("Add to playlist").closest(".entry")!);
    await fireEvent.click(screen.getByRole("menuitem", { name: "Road trip" }));
    expect(ran).toBe("road trip");
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("closes on Escape without running anything", async () => {
    render(ContextMenu);
    menu.show(new MouseEvent("contextmenu"), [{ label: "Delete", danger: true, action: () => {} }]);
    await flush();
    expect(screen.getByRole("menuitem", { name: "Delete" })).toHaveClass("danger");
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
  });
});


describe("touch controls", () => {
  it("opens a track menu and its playlist submenu with taps", async () => {
    render(TrackList, { tracks: [makeTrack(901)] });
    render(ContextMenu);
    await fireEvent.click(screen.getByRole("button", { name: "Track actions" }));
    const parent = screen.getByRole("menuitem", { name: "Add to playlist" });
    await fireEvent.pointerEnter(parent.closest(".entry")!);
    await fireEvent.click(parent);
    expect(screen.getByRole("menuitem", { name: "New playlist" })).toBeInTheDocument();
    menu.close();
  });

  it("opens a track menu and navigates to Find in playlists", async () => {
    const target = makeTrack(902);
    render(TrackList, { tracks: [target] });
    render(ContextMenu);
    await fireEvent.click(screen.getByRole("button", { name: "Track actions" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Find in playlists" }));
    expect(nav.current).toEqual({ name: "track-playlists", track: target });
    menu.close();
  });
});
