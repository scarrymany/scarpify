<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import Check from "phosphor-svelte/lib/Check";
  import Plus from "phosphor-svelte/lib/Plus";
  import { siInstagram, siShazam, siTiktok, siYoutubeshorts } from "simple-icons";
  import Artwork from "./Artwork.svelte";
  import CollectionCover from "./CollectionCover.svelte";
  import PlayPauseIcon from "./PlayPauseIcon.svelte";
  import ProviderBadge from "./ProviderBadge.svelte";
  import { api, errorMessage } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { library } from "$lib/state/library.svelte";
  import { nav } from "$lib/state/nav.svelte";
  import { player } from "$lib/state/player.svelte";
  import { search } from "$lib/state/search.svelte";
  import { toasts } from "$lib/state/toasts.svelte";
  import { motion } from "$lib/motion";
  import { trackKey, type Recognition, type Track } from "$lib/types";

  interface Props {
    onclose: () => void;
  }

  let { onclose }: Props = $props();

  type Song = Extract<Recognition, { status: "found" | "notPlayable" }>;

  /** Mirrors the backend's link checks so obvious mistakes are caught before a request. */
  const SERVICES = [
    {
      logo: siTiktok,
      color: "var(--text)",
      link: /^(https?:\/\/)?([\w-]+\.)*tiktok\.com\/[^?#]/i,
    },
    {
      logo: siInstagram,
      color: "var(--instagram)",
      link: /^(https?:\/\/)?([\w-]+\.)*instagram\.com\/([\w.]+\/)?(reels?|p|tv|share)\/[\w-]/i,
    },
    {
      logo: siYoutubeshorts,
      color: "var(--youtube)",
      link: /^(https?:\/\/)?(([\w-]+\.)*youtube\.com\/((shorts|live|embed)\/|watch\?(.*&)?v=)|youtu\.be\/)[\w-]/i,
    },
  ];

  let link = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let song = $state.raw<Song | null>(null);
  let dialog = $state<HTMLElement>();
  let input = $state<HTMLInputElement>();

  const detected = $derived(SERVICES.find((service) => service.link.test(link.trim())) ?? null);

  // The input is out of reach while the video is listened to and gone once the song is found.
  $effect(() => {
    if (busy) return;
    (input ?? dialog)?.focus();
    input?.select();
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!detected) {
      error = i18n.t.shazam.invalid;
      return;
    }

    busy = true;
    error = null;
    try {
      const recognition = await api.recognizeVideo(link.trim());
      if (recognition.status === "found" || recognition.status === "notPlayable") song = recognition;
      else error = i18n.t.shazam[recognition.status];
    } catch (err) {
      error = format(i18n.t.errors.generic, { error: errorMessage(err) });
    } finally {
      busy = false;
    }
  }

  function isCurrent(track: Track): boolean {
    return player.current !== null && trackKey(player.current) === trackKey(track);
  }

  function play(track: Track) {
    if (isCurrent(track)) player.toggle();
    else player.playTracks([track]);
  }

  function addToLiked(track: Track) {
    library.toggleLike(track);
    toasts.show(format(i18n.t.playlist.added, { name: i18n.t.nav.liked }));
    onclose();
  }

  function addToPlaylist(id: string, track: Track) {
    void library.addTracks(id, [track]);
    onclose();
  }

  function addToNewPlaylist(track: Track) {
    void library.addToNewPlaylist([track]);
    onclose();
  }

  function searchManually(title: string, artist: string) {
    search.setQuery(`${artist} ${title}`);
    nav.go({ name: "search" });
    onclose();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") onclose();
  }
</script>

<svelte:window {onkeydown} />

<div class="backdrop" transition:fade={motion(180)} onclick={onclose} aria-hidden="true"></div>
<div
  bind:this={dialog}
  class="dialog"
  role="dialog"
  aria-modal="true"
  aria-labelledby="shazam-title"
  tabindex="-1"
  transition:scale={motion(260, { start: 0.97 })}
>
  {#if song?.status === "found"}
    {@const track = song.track}
    {@const playing = isCurrent(track) && player.status === "playing"}
    {@const liked = library.isLiked(track)}
    <div class="song">
      <Artwork src={track.artwork} size="88px" radius="var(--radius-card)" eager />
      <div class="song-text">
        <h2 id="shazam-title">{track.title}</h2>
        <p class="artists">{track.artists.join(", ")}</p>
        <ProviderBadge provider={track.provider} />
      </div>
      <button class="play" aria-label={playing ? i18n.t.track.pause : i18n.t.track.play} onclick={() => play(track)}>
        <PlayPauseIcon {playing} />
      </button>
    </div>

    <h3 id="shazam-playlists">{i18n.t.playlist.addTo}</h3>
    <div class="playlists" role="group" aria-labelledby="shazam-playlists">
      <button class="entry" onclick={() => addToNewPlaylist(track)}>
        <span class="new"><Plus weight="bold" /></span>
        <span class="name">{i18n.t.playlist.newPlaylist}</span>
      </button>
      <button class="entry" disabled={liked} onclick={() => addToLiked(track)}>
        <Artwork src={null} fallback="heart" size="40px" />
        <span class="name">{i18n.t.nav.liked}</span>
        {#if liked}<Check weight="bold" />{/if}
      </button>
      {#each library.userPlaylists as playlist (playlist.id)}
        {@const added = playlist.tracks.some((t) => trackKey(t) === trackKey(track))}
        <button class="entry" disabled={added} onclick={() => addToPlaylist(playlist.id, track)}>
          <CollectionCover collection={playlist} size="40px" />
          <span class="name">{playlist.name}</span>
          {#if added}<Check weight="bold" />{/if}
        </button>
      {/each}
    </div>

    <div class="actions">
      <button class="pill-button secondary" onclick={() => (song = null)}>{i18n.t.shazam.another}</button>
      <button class="pill-button secondary" onclick={onclose}>{i18n.t.window.close}</button>
    </div>
  {:else if song}
    {@const { title, artist } = song}
    <h2 id="shazam-title">{title}</h2>
    <p class="artists">{artist}</p>
    <p class="body">{i18n.t.shazam.notPlayable}</p>
    <div class="actions">
      <button class="pill-button secondary" onclick={() => (song = null)}>{i18n.t.shazam.another}</button>
      <button class="pill-button primary" onclick={() => searchManually(title, artist)}>
        {i18n.t.shazam.searchManually}
      </button>
    </div>
  {:else}
    <div class="services">
      {#each SERVICES as service (service.logo.slug)}
        <span class="service" class:dimmed={detected !== null && detected !== service} style:--brand={service.color}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d={service.logo.path} /></svg>
          {service.logo.title}
        </span>
      {/each}
    </div>
    <h2 id="shazam-title">
      <span class="logo" class:listening={busy}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d={siShazam.path} /></svg>
      </span>
      {i18n.t.shazam.title}
    </h2>
    <p class="body">{i18n.t.shazam.body}</p>

    <form onsubmit={submit} novalidate>
      <label for="shazam-link" class="sr-only">{i18n.t.shazam.title}</label>
      <input
        id="shazam-link"
        bind:this={input}
        bind:value={link}
        oninput={() => (error = null)}
        type="url"
        spellcheck="false"
        autocomplete="off"
        placeholder={i18n.t.importer.placeholder}
        aria-invalid={error !== null}
        aria-describedby={error ? "shazam-error" : undefined}
        disabled={busy}
      />
      {#if error}
        <p id="shazam-error" class="error" role="alert">{error}</p>
      {/if}
      <div class="actions">
        <button type="button" class="pill-button secondary" onclick={onclose}>{i18n.t.importer.cancel}</button>
        <button type="submit" class="pill-button primary" disabled={busy || link.trim() === ""}>
          {busy ? i18n.t.shazam.working : i18n.t.shazam.submit}
        </button>
      </div>
    </form>
  {/if}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--layer-dialog);
    background: rgb(0 0 0 / 0.55);
  }

  .dialog {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: var(--layer-dialog);
    width: min(500px, calc(100vw - 32px));
    padding: 28px;
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    box-shadow: var(--shadow);
    translate: -50% -50%;
  }

  .services {
    display: flex;
    gap: 16px;
    margin-bottom: 18px;
  }

  .service {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
    font-size: 13px;
    font-weight: 500;
    line-height: 1;
    transition: opacity var(--base) var(--ease);
  }

  .service svg {
    width: 16px;
    height: 16px;
    fill: var(--brand);
  }

  .service.dimmed {
    opacity: 0.3;
  }

  h2 {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 20px;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .logo {
    position: relative;
    display: grid;
    flex: none;
  }

  .logo svg {
    width: 28px;
    height: 28px;
    fill: var(--shazam);
  }

  @media (prefers-reduced-motion: no-preference) {
    :global(:root:not([data-motion="off"])) .logo.listening::before {
      content: "";
      position: absolute;
      inset: 0;
      border-radius: 999px;
      background: var(--shazam);
      animation: ripple 1.4s var(--ease) infinite;
    }
  }

  @keyframes ripple {
    from {
      opacity: 0.6;
    }
    to {
      opacity: 0;
      transform: scale(2);
    }
  }

  .body {
    margin-top: 8px;
    color: var(--text-muted);
    line-height: 1.5;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 20px;
  }

  input {
    height: 44px;
    padding: 0 14px;
    border: 0;
    border-radius: var(--radius-card);
    background: var(--surface-hover);
    box-shadow: inset 0 0 0 1px var(--line);
    outline: 0;
    transition: box-shadow var(--fast) var(--ease);
  }

  input:focus {
    box-shadow: inset 0 0 0 2px var(--text);
  }

  input[aria-invalid="true"] {
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  input::placeholder {
    color: var(--text-faint);
  }

  .error {
    color: var(--danger);
    font-size: 13px;
  }

  .song {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  .song-text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .song h2 {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .artists {
    color: var(--text-muted);
  }

  .song .artists {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .play {
    display: grid;
    flex: none;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-contrast);
    font-size: 20px;
    transition: transform var(--fast) var(--ease);
  }

  .play:active {
    transform: scale(0.94);
  }

  h3 {
    margin-top: 24px;
    font-size: 14px;
    font-weight: 600;
  }

  .playlists {
    display: flex;
    flex-direction: column;
    max-height: min(280px, 40vh);
    margin: 8px -8px 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .entry {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    padding: 8px;
    border-radius: var(--radius-card);
    text-align: left;
    transition: background-color var(--fast) var(--ease);
  }

  .entry:hover:not(:disabled) {
    background: var(--surface-hover);
  }

  .new {
    display: grid;
    flex: none;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-small);
    background: var(--surface-active);
    font-size: 18px;
  }

  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
  }

  .body + .actions {
    margin-top: 20px;
  }
</style>
