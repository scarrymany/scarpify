<script lang="ts">
  import { onMount } from "svelte";
  import Check from "phosphor-svelte/lib/Check";
  import Plus from "phosphor-svelte/lib/Plus";
  import Shuffle from "phosphor-svelte/lib/Shuffle";
  import Artwork from "$lib/components/Artwork.svelte";
  import PlayPauseIcon from "$lib/components/PlayPauseIcon.svelte";
  import ProviderBadge from "$lib/components/ProviderBadge.svelte";
  import TrackList from "$lib/components/TrackList.svelte";
  import { api, errorMessage } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { releaseSourceUrl } from "$lib/playlists";
  import { library } from "$lib/state/library.svelte";
  import { nav } from "$lib/state/nav.svelte";
  import { player } from "$lib/state/player.svelte";
  import { toasts } from "$lib/state/toasts.svelte";
  import { trackKey, type Provider, type ReleaseDetails, type Track } from "$lib/types";

  interface Props {
    provider: Provider;
    id: string;
  }

  let { provider, id }: Props = $props();

  let release = $state<ReleaseDetails | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);

  const t = $derived(i18n.t);
  const tracks = $derived<Track[]>(release?.tracks ?? []);
  const keys = $derived(new Set(tracks.map(trackKey)));
  const playingHere = $derived(
    player.status === "playing" && player.current !== null && keys.has(trackKey(player.current)),
  );
  const sourceUrl = $derived(release ? releaseSourceUrl(release.provider, id, release.url) : null);
  const savedCollection = $derived(sourceUrl ? library.findBySource(sourceUrl) : undefined);

  onMount(() => {
    let current = true;
    api.releaseTracks(provider, id).then(
      (next) => {
        if (current) release = next;
      },
      (err) => {
        if (current) error = errorMessage(err);
      },
    );
    return () => {
      current = false;
    };
  });

  function play() {
    if (tracks.length === 0) return;
    if (playingHere) player.toggle();
    else player.playTracks(tracks);
  }

  function shufflePlay() {
    if (tracks.length === 0) return;
    if (!player.shuffle) player.toggleShuffle();
    player.playTracks(tracks, Math.floor(Math.random() * tracks.length));
  }

  async function saveToLibrary() {
    if (!release || !sourceUrl || saving) return;
    if (savedCollection) {
      nav.go({ name: "collection", id: savedCollection.id });
      return;
    }
    saving = true;
    try {
      const saved = await library.saveRelease(release, sourceUrl);
      toasts.show(format(t.collection.savedToast, { name: saved.name }));
    } catch (err) {
      toasts.error(format(t.errors.generic, { error: errorMessage(err) }));
    } finally {
      saving = false;
    }
  }

  function kindLabel(kind: string | undefined): string {
    if (kind === "album") return t.artist.album;
    return t.artist.playlist;
  }
</script>

<div class="release">
  {#if error}
    <div class="idle">
      <h1>{t.collection.notFound}</h1>
      <p>{error}</p>
    </div>
  {:else if !release}
    <div class="idle" aria-busy="true"><p>{t.artist.loading}</p></div>
  {:else}
    <header class="hero">
      {#if release.artwork}
        <img class="backdrop" src={release.artwork} alt="" aria-hidden="true" referrerpolicy="no-referrer" />
      {/if}
      <div class="hero-content">
        <Artwork src={release.artwork} size="168px" radius="var(--radius-card)" eager />
        <div class="info">
          <span class="kind">{kindLabel(release.kind)}</span>
          <h1>{release.name}</h1>
          <div class="meta">
            {#if release.owner}<span class="owner">{release.owner}</span>{/if}
            <span>{i18n.plural(t.plural.tracks, tracks.length)}</span>
          </div>
          <ProviderBadge provider={release.provider} />
        </div>
      </div>
    </header>
    <div class="actions">
      <button class="play" aria-label={playingHere ? t.player.pause : t.artist.play} disabled={tracks.length === 0} onclick={play}>
        <PlayPauseIcon playing={playingHere} />
      </button>
      <button class="icon-button large" aria-label={t.artist.shuffle} title={t.artist.shuffle} disabled={tracks.length === 0} onclick={shufflePlay}>
        <Shuffle />
      </button>
      <button
        class="save-button"
        class:saved={savedCollection !== undefined}
        disabled={saving || tracks.length === 0}
        onclick={saveToLibrary}
      >
        {#if savedCollection}
          <Check weight="bold" />
          <span>{t.collection.savedInLibrary}</span>
        {:else}
          <Plus weight="bold" />
          <span>{t.collection.saveToLibrary}</span>
        {/if}
      </button>
    </div>
    <TrackList {tracks} showAlbum={tracks.some((track) => track.album)} showHeader={false} />
  {/if}
</div>

<style>
  .release { padding-bottom: 48px; }
  .idle { padding: 32px 24px; }
  .idle h1 { font-size: 24px; font-weight: 700; }
  .idle p { margin-top: 8px; color: var(--text-muted); }
  .hero { position: relative; overflow: hidden; padding: 48px 24px 16px; }
  .backdrop {
    position: absolute; inset: -40px; width: calc(100% + 80px); height: calc(100% + 80px);
    object-fit: cover; filter: blur(60px) saturate(1.4); opacity: 0.45; pointer-events: none;
  }
  .hero::after {
    content: ""; position: absolute; inset: 0;
    background: linear-gradient(to bottom, transparent 20%, var(--surface)); pointer-events: none;
  }
  .hero-content { position: relative; z-index: 1; display: flex; align-items: flex-end; gap: 20px; }
  .info { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .kind { color: var(--text-muted); font-size: 13px; font-weight: 600; }
  h1 { font-size: clamp(28px, 4vw, 48px); font-weight: 750; letter-spacing: -0.03em; overflow-wrap: anywhere; }
  .meta { display: flex; flex-wrap: wrap; gap: 6px; color: var(--text-muted); font-size: 14px; }
  .owner { color: var(--text); font-weight: 600; }
  .owner::after { content: "·"; margin-left: 6px; color: var(--text-muted); }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 8px 24px 20px; }
  .play {
    display: grid; place-items: center; width: 56px; height: 56px; border-radius: 999px;
    background: var(--accent); color: var(--accent-contrast); font-size: 22px;
  }
  .save-button {
    display: inline-flex; align-items: center; gap: 8px; height: 40px; padding: 0 16px;
    border-radius: 999px; background: var(--surface-hover); color: var(--text);
    font-size: 13.5px; font-weight: 600;
    transition: background-color var(--fast) var(--ease), color var(--fast) var(--ease);
  }
  .save-button:hover:not(:disabled) { background: var(--surface-active); }
  .save-button.saved {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
  }
  .save-button:disabled { opacity: 0.5; }
  @media (max-width: 900px) {
    .hero { padding: 28px 16px 12px; }
    .hero-content :global(.artwork) { width: 120px !important; height: 120px !important; }
    .actions { padding-left: 16px; padding-right: 16px; }
  }
</style>
