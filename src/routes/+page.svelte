<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { menu } from "$lib/state/menu.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { isAndroid } from "$lib/platform";
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import PlayerBar from "$lib/components/PlayerBar.svelte";
  import QueuePanel from "$lib/components/QueuePanel.svelte";
  import ImportDialog from "$lib/components/ImportDialog.svelte";
  import ShazamDialog from "$lib/components/ShazamDialog.svelte";
  import Toasts from "$lib/components/Toasts.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import SendToPcDialog from "$lib/components/SendToPcDialog.svelte";
  import ReceiveFromPhoneDialog from "$lib/components/ReceiveFromPhoneDialog.svelte";
  import LyricsPanel from "$lib/components/LyricsPanel.svelte";
  import HomeView from "$lib/views/HomeView.svelte";
  import SearchView from "$lib/views/SearchView.svelte";
  import CollectionView from "$lib/views/CollectionView.svelte";
  import ArtistView from "$lib/views/ArtistView.svelte";
  import ReleaseView from "$lib/views/ReleaseView.svelte";
  import TrackPlaylistsView from "$lib/views/TrackPlaylistsView.svelte";
  import SettingsView from "$lib/views/SettingsView.svelte";
  import { api, errorMessage, onMediaControl, onTrayToggle } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { library } from "$lib/state/library.svelte";
  import { nav } from "$lib/state/nav.svelte";
  import { player } from "$lib/state/player.svelte";
  import { settings } from "$lib/state/settings.svelte";
  import { toasts } from "$lib/state/toasts.svelte";
  import { motion } from "$lib/motion";
  import { applyTerminalHandoff, currentPrefs, syncTerminalPrefs } from "$lib/terminal";
  import { trackKey } from "$lib/types";

  import { supportsDiscordPresence } from "$lib/platform";

  let titleBar: TitleBar;
  let libraryOpen = $state(false);
  let queueOpen = $state(false);
  let importOpen = $state(false);
  let shazamOpen = $state(false);
  /** Syncing waits for the terminal's settings to be applied, or it would overwrite them. */
  let handoffDone = $state(false);

  const route = $derived(nav.current);
  $effect(() => { void nav.current; libraryOpen = false; });

  const routeKey = $derived(
    route.name === "collection" ? `collection:${route.id}`
    : route.name === "artist" ? `artist:${route.provider}:${route.id}`
    : route.name === "release" ? `release:${route.provider}:${route.id}`
    : route.name === "track-playlists" ? `track-playlists:${trackKey(route.track)}`
    : route.name,
  );
  const collection = $derived(route.name === "collection" ? library.collection(route.id) : undefined);

  function remoteControl(action: string) {
    if (action === "next") player.next();
    else if (action === "previous") player.previous();
    else if (action === "toggle") player.toggle();
  }

  $effect(() => {
    if (!isAndroid) return;
    const track = player.current;
    const liked = track ? library.isLiked(track) : false;
    void api.syncMediaSession({
      liked,
      repeat: player.repeat,
      shuffle: player.shuffle,
      artwork: track?.artwork ?? null,
    }).catch(() => {});
  });

  onMount(() => {
    const report = (error: unknown) => toasts.error(format(i18n.t.errors.generic, { error: errorMessage(error) }));
    const persist = () => player.persistSession();
    document.addEventListener("visibilitychange", persist);
    window.addEventListener("pagehide", persist);
    const thumbbar = listen<string>("thumbbar", ({ payload }) => remoteControl(payload));
    const media = isAndroid
      ? listen<string>("media-control", ({ payload }) => {
          if (payload === "next") player.next();
          else if (payload === "previous") player.previous();
          else if (payload === "like" && player.current) library.toggleLike(player.current);
          else if (payload === "repeat") player.cycleRepeat();
          else if (payload === "shuffle") player.toggleShuffle();
          else if (payload.startsWith("seek:")) {
            const position = Number(payload.slice(5));
            if (Number.isFinite(position)) player.seek(position);
          }
          else if (payload === "back") {
            if (menu.current) menu.close();
            else if (ui.confirmRequest) ui.answer(false);
            else if (ui.showCodeOpen) ui.showCodeOpen = false;
            else if (ui.enterCodeOpen) ui.enterCodeOpen = false;
            else if (ui.lyricsOpen) ui.lyricsOpen = false;
            else if (importOpen) window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
            else if (queueOpen) queueOpen = false;
            else if (libraryOpen) libraryOpen = false;
            else if (nav.canBack) nav.back();
            else void invoke("background_app").catch(report);
          }
        })
      : Promise.resolve(() => {});
    // Settings changed in the terminal mode come first, so the player starts with them.
    applyTerminalHandoff()
      .catch(report)
      .finally(() => {
        handoffDone = true;
        player.init().catch(report);
        library.init().catch(report);
        if (settings.audioDevice) api.setAudioDevice(settings.audioDevice).catch(report);
      });
    return () => {
      persist();
      document.removeEventListener("visibilitychange", persist);
      window.removeEventListener("pagehide", persist);
      void media.then((unlisten) => unlisten());
      void thumbbar.then((unlisten) => unlisten());
    };
  });

  $effect(() => {
    void player.queue; void player.index;
    untrack(() => player.persistSession());
  });

  $effect(() => {
    if (!supportsDiscordPresence) return;
    void api.setPresenceEnabled(settings.discordPresence);
  });

  onMount(() => {
    const listeners = [onTrayToggle(() => player.toggle()), onMediaControl((control) => player.control(control))];
    return () => listeners.forEach((unlisten) => void unlisten.then((stop) => stop()));
  });

  $effect(() => {
    if (!handoffDone) return;
    syncTerminalPrefs(currentPrefs());
  });

  $effect(() => {
    if (library.ready && route.name === "collection" && !collection) {
      nav.forget((r) => r.name === "collection" && r.id === route.id);
    }
  });

  function isTyping(target: EventTarget | null): boolean {
    return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Tab") document.documentElement.dataset.keyboardNav = "";
    if ((event.ctrlKey && (event.key === "l" || event.key === "f")) || (event.key === "/" && !isTyping(event.target))) {
      event.preventDefault();
      titleBar.focusSearch();
      return;
    }
    if (event.altKey && event.key === "ArrowLeft") nav.back();
    else if (event.altKey && event.key === "ArrowRight") nav.forward();
    else if (event.key === "MediaPlayPause") player.toggle();
    else if (event.key === "MediaTrackNext") player.next();
    else if (event.key === "MediaTrackPrevious") player.previous();
    else if (isTyping(event.target)) return;
    else if (event.code === "Space") {
      // Space is play/pause everywhere, like in Spotify. A focused button (say, minimize
      // after a click) would otherwise be pressed by it; Enter still activates buttons.
      event.preventDefault();
      if (!event.repeat) player.toggle();
    } else if (event.ctrlKey && event.key === "ArrowRight") player.next();
    else if (event.ctrlKey && event.key === "ArrowLeft") player.previous();
  }

  /** Buttons activate on Space release, so the release must be swallowed as well. */
  function onkeyup(event: KeyboardEvent) {
    if (event.code === "Space" && !isTyping(event.target)) event.preventDefault();
  }

  function onpointerdown() {
    delete document.documentElement.dataset.keyboardNav;
  }

  /** Mouse back and forward buttons navigate like in a browser. */
  function onmouseup(event: MouseEvent) {
    if (event.button === 3) nav.back();
    if (event.button === 4) nav.forward();
  }
</script>

<svelte:window {onkeydown} {onkeyup} {onpointerdown} {onmouseup} />

<div class="app" class:with-queue={queueOpen} oncontextmenu={(e) => e.preventDefault()} role="presentation">
  <TitleBar bind:this={titleBar} ontogglelibrary={() => (libraryOpen = !libraryOpen)} />
  {#if libraryOpen}<button class="library-backdrop" aria-label={i18n.t.window.close} onclick={() => (libraryOpen = false)}></button>{/if}
  <div class="sidebar-slot" class:mobile-open={libraryOpen}>
    <Sidebar onimport={() => { libraryOpen = false; importOpen = true; }} onshazam={() => { libraryOpen = false; shazamOpen = true; }} />
  </div>

  <main class="main">
    {#key routeKey}
      <div class="view" in:fade={motion(220)}>
        {#if route.name === "home"}
          <HomeView onsearch={() => titleBar.focusSearch()} onimport={() => (importOpen = true)} />
        {:else if route.name === "search"}
          <SearchView />
        {:else if route.name === "liked"}
          <CollectionView
            title={i18n.t.nav.liked}
            tracks={library.liked}
            emptyTitle={i18n.t.collection.likedEmptyTitle}
            emptyBody={i18n.t.collection.likedEmptyBody}
            onmove={(from, to) => library.moveLiked(from, to)}
          />
        {:else if route.name === "collection" && collection}
          <CollectionView {collection} />
        {:else if route.name === "artist"}
          <ArtistView provider={route.provider} id={route.id} />
        {:else if route.name === "release"}
          <ReleaseView provider={route.provider} id={route.id} />
        {:else if route.name === "track-playlists"}
          <TrackPlaylistsView track={route.track} />
        {:else if route.name === "settings"}
          <SettingsView />
        {/if}
      </div>
    {/key}
  </main>

  <!-- Kept mounted so it can slide out instead of disappearing. -->
  <div class="queue-slot" class:open={queueOpen} inert={!queueOpen} aria-hidden={!queueOpen}>
    <QueuePanel onclose={() => (queueOpen = false)} />
  </div>

  <PlayerBar {queueOpen} ontogglequeue={() => (queueOpen = !queueOpen)} />
</div>

{#if importOpen}
  <ImportDialog onclose={() => (importOpen = false)} />
{/if}

{#if shazamOpen}
  <ShazamDialog onclose={() => (shazamOpen = false)} />
{/if}

<ContextMenu />
<ConfirmDialog />
<Toasts />

{#if ui.showCodeOpen}
  <SendToPcDialog onclose={() => (ui.showCodeOpen = false)} />
{/if}
{#if ui.enterCodeOpen}
  <ReceiveFromPhoneDialog onclose={() => (ui.enterCodeOpen = false)} />
{/if}
{#if ui.lyricsOpen}
  <LyricsPanel onclose={() => (ui.lyricsOpen = false)} />
{/if}

<style>
  .app {
    display: grid;
    grid-template-areas:
      "titlebar titlebar titlebar"
      "sidebar main queue"
      "player player player";
    /* Gaps live inside the columns, so a closed queue leaves no extra gutter. */
    grid-template-columns: var(--sidebar-width) minmax(0, 1fr) 0px;
    grid-template-rows: var(--titlebar-height) minmax(0, 1fr) var(--playerbar-height);
    position: relative;
    height: 100vh;
    padding: 0 8px;
    overflow: hidden;
    /* Hidden overflow can still be scrolled by focus; clipped overflow cannot. */
    overflow: clip;
  }

  .app.with-queue {
    grid-template-columns: var(--sidebar-width) minmax(0, 1fr) calc(var(--queue-width) + 8px);
  }

  .main {
    grid-area: main;
    margin-left: 8px;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background: var(--surface);
  }

  .view {
    height: 100%;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  /*
   * The grid column only reserves space and switches in a single step: animating its width
   * reflowed the card grids on every frame. The panel itself slides over that space with a
   * compositor-only transform.
   */
  .queue-slot {
    position: absolute;
    top: var(--titlebar-height);
    right: 8px;
    bottom: var(--playerbar-height);
    display: flex;
    transform: translateX(calc(100% + 16px));
    transition: transform var(--slow) var(--ease);
    will-change: transform;
  }

  .queue-slot.open {
    transform: none;
  }
  .sidebar-slot { grid-area: sidebar; display: flex; min-height: 0; }
  .sidebar-slot :global(.sidebar) { width: 100%; }
  .library-backdrop { display: none; }
  @media (max-width: 900px) {
    .app, .app.with-queue {
      --titlebar-height: 56px;
      --playerbar-height: 170px;
      --queue-width: calc(100vw - 16px);
      grid-template-areas: "titlebar" "main" "player";
      grid-template-columns: minmax(0, 1fr);
      height: 100dvh;
      padding: env(safe-area-inset-top) 8px env(safe-area-inset-bottom);
    }
    .main { margin-left: 0; }
    .sidebar-slot {
      position: absolute; z-index: 30; left: 8px;
      top: calc(var(--titlebar-height) + env(safe-area-inset-top));
      bottom: calc(var(--playerbar-height) + env(safe-area-inset-bottom));
      width: min(320px, calc(100vw - 32px)); display: none;
    }
    .sidebar-slot.mobile-open { display: flex; }
    .library-backdrop { display: block; position: fixed; inset: 0; background: #0009; z-index: 29; }
    .queue-slot { z-index: 28; top: calc(var(--titlebar-height) + env(safe-area-inset-top)); bottom: calc(var(--playerbar-height) + env(safe-area-inset-bottom)); }
  }
</style>
