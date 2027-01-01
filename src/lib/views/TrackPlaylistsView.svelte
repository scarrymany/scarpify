<script lang="ts">
  import { onMount } from "svelte";
  import WarningCircle from "phosphor-svelte/lib/WarningCircle";
  import Artwork from "$lib/components/Artwork.svelte";
  import PlayPauseIcon from "$lib/components/PlayPauseIcon.svelte";
  import ProviderBadge from "$lib/components/ProviderBadge.svelte";
  import { api, errorMessage } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { findLocalPlaylistsForTrack, mergeOnlinePlaylists } from "$lib/playlists";
  import { library } from "$lib/state/library.svelte";
  import { nav } from "$lib/state/nav.svelte";
  import { player } from "$lib/state/player.svelte";
  import { SEARCH_PROVIDERS, type SearchProvider } from "$lib/state/search.svelte";
  import { trackKey, type PlaylistProviderResult, type PlaylistSummary, type SavedCollection, type Track } from "$lib/types";

  interface Props {
    track: Track;
  }

  let { track }: Props = $props();

  type Filter = "all" | SearchProvider;
  const SKELETON_CARDS = 6;

  let filter = $state<Filter>("all");
  let results = $state<Record<SearchProvider, PlaylistProviderResult | null>>({
    youtube: null,
    soundcloud: null,
  });
  let pending = $state<Record<SearchProvider, boolean>>({
    youtube: true,
    soundcloud: true,
  });

  const t = $derived(i18n.t);
  const localPlaylists = $derived(findLocalPlaylistsForTrack(library.collections, track));
  const onlinePlaylists = $derived.by(() => {
    const youtube = results.youtube?.playlists ?? [];
    const soundcloud = results.soundcloud?.playlists ?? [];
    if (filter === "all") return mergeOnlinePlaylists(youtube, soundcloud);
    return filter === "youtube" ? mergeOnlinePlaylists(youtube, []) : mergeOnlinePlaylists(soundcloud, []);
  });
  const shownProviders = $derived(filter === "all" ? SEARCH_PROVIDERS : [filter]);
  const waiting = $derived(shownProviders.some((p) => pending[p]));
  const failures = $derived(shownProviders.filter((p) => results[p]?.error));
  const trackPlaying = $derived(
    player.status === "playing" && player.current !== null && trackKey(player.current) === trackKey(track),
  );

  onMount(() => {
    let active = true;
    const loaders: Record<SearchProvider, (item: Track) => Promise<PlaylistProviderResult>> = {
      youtube: api.trackPlaylistsYoutube,
      soundcloud: api.trackPlaylistsSoundcloud,
    };

    for (const provider of SEARCH_PROVIDERS) {
      loaders[provider](track)
        .catch((err): PlaylistProviderResult => ({ playlists: [], error: errorMessage(err) }))
        .then((res) => {
          if (!active) return;
          results[provider] = res;
          pending[provider] = false;
        });
    }

    return () => {
      active = false;
    };
  });

  function togglePlay() {
    if (trackPlaying) player.toggle();
    else player.playTracks([track], 0);
  }

  function openLocal(collection: SavedCollection) {
    nav.go({ name: "collection", id: collection.id });
  }

  function openOnline(playlist: PlaylistSummary) {
    nav.go({ name: "release", provider: playlist.provider, id: playlist.id });
  }

  function localArtwork(collection: SavedCollection): string | null {
    return collection.customArtwork ?? collection.artwork ?? collection.tracks[0]?.artwork ?? null;
  }

  function playlistMeta(playlist: PlaylistSummary): string {
    const parts: string[] = [];
    if (playlist.owner) parts.push(playlist.owner);
    if (playlist.trackCount !== null && playlist.trackCount > 0) {
      parts.push(i18n.plural(t.plural.tracks, playlist.trackCount));
    }
    return parts.join(" · ") || t.search.playlist;
  }

  function filterLabel(value: Filter): string {
    return value === "all" ? t.search.all : t.providers[value];
  }
</script>

<div class="track-playlists">
  <header class="hero">
    {#if track.artwork}
      <img class="backdrop" src={track.artwork} alt="" aria-hidden="true" referrerpolicy="no-referrer" />
    {/if}
    <div class="hero-content">
      <Artwork src={track.artwork} size="136px" radius="var(--radius-card)" eager />
      <div class="info">
        <span class="kind">{t.trackPlaylists.title}</span>
        <h1>{track.title}</h1>
        <p class="artists">{track.artists.join(", ")}</p>
        <div class="meta-row">
          <ProviderBadge provider={track.provider} />
          <button
            class="play-pill"
            aria-label={trackPlaying ? t.player.pause : t.player.play}
            onclick={togglePlay}
          >
            <PlayPauseIcon playing={trackPlaying} />
            <span>{trackPlaying ? t.player.pause : t.player.play}</span>
          </button>
        </div>
      </div>
    </div>
  </header>

  <div class="body">
    {#if localPlaylists.length > 0}
      <section>
        <h2>{t.trackPlaylists.local}</h2>
        <div class="grid">
          {#each localPlaylists as collection (`local:${collection.id}`)}
            <button class="card" onclick={() => openLocal(collection)}>
              <span class="cover">
                <Artwork src={localArtwork(collection)} size="100%" radius="var(--radius-card)" />
              </span>
              <span class="card-title">{collection.name}</span>
              <span class="card-meta">{i18n.plural(t.plural.tracks, collection.tracks.length)}</span>
              <span class="badge-pill">{t.trackPlaylists.containsTrack}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}

    <section>
      <div class="section-head">
        <h2>{t.trackPlaylists.online}</h2>
        <div class="filters" role="tablist">
          {#each ["all", ...SEARCH_PROVIDERS] as const as value (value)}
            <button
              class="chip"
              role="tab"
              aria-selected={filter === value}
              onclick={() => (filter = value)}
            >
              {filterLabel(value)}
            </button>
          {/each}
        </div>
      </div>

      {#each failures as provider (provider)}
        <p class="notice">
          <WarningCircle weight="fill" />
          {format(t.search.providerError, { provider: t.providers[provider], error: results[provider]?.error ?? "" })}
        </p>
      {/each}

      {#if onlinePlaylists.length === 0 && waiting}
        <div class="grid" aria-busy="true">
          {#each { length: SKELETON_CARDS } as _, i (i)}
            <div class="card skeleton-card">
              <span class="skeleton cover-skeleton"></span>
              <span class="skeleton" style:width="78%" style:height="13px"></span>
              <span class="skeleton" style:width="52%" style:height="11px"></span>
            </div>
          {/each}
        </div>
      {:else if onlinePlaylists.length > 0}
        <div class="grid">
          {#each onlinePlaylists as playlist (`${playlist.provider}:${playlist.id}`)}
            <button class="card" onclick={() => openOnline(playlist)}>
              <span class="cover">
                <Artwork src={playlist.artwork} size="100%" radius="var(--radius-card)" />
              </span>
              <span class="card-title">{playlist.name}</span>
              <span class="card-meta">{playlistMeta(playlist)}</span>
              <div class="card-footer">
                <ProviderBadge provider={playlist.provider} />
                {#if playlist.verifiedTrack}
                  <span class="badge-pill">{t.trackPlaylists.containsTrack}</span>
                {/if}
              </div>
            </button>
          {/each}
        </div>
      {:else if !waiting && failures.length === 0 && localPlaylists.length === 0}
        <div class="idle">
          <h3>{t.trackPlaylists.empty}</h3>
          <p>{t.trackPlaylists.emptyHint}</p>
        </div>
      {:else if !waiting && failures.length === 0}
        <div class="idle">
          <p>{t.trackPlaylists.emptyHint}</p>
        </div>
      {/if}
    </section>
  </div>
</div>

<style>
  .track-playlists {
    padding-bottom: 48px;
  }

  .hero {
    position: relative;
    overflow: hidden;
    padding: 40px 24px 20px;
  }

  .backdrop {
    position: absolute;
    inset: -40px;
    width: calc(100% + 80px);
    height: calc(100% + 80px);
    object-fit: cover;
    filter: blur(60px) saturate(1.4);
    opacity: 0.4;
    pointer-events: none;
  }

  .hero::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(to bottom, transparent 20%, var(--surface));
    pointer-events: none;
  }

  .hero-content {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 20px;
  }

  .info {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .kind {
    color: var(--text-muted);
    font-size: 13px;
    font-weight: 600;
  }

  h1 {
    font-size: clamp(24px, 3.6vw, 40px);
    font-weight: 750;
    letter-spacing: -0.025em;
    overflow-wrap: anywhere;
  }

  .artists {
    color: var(--text-muted);
    font-size: 15px;
  }

  .meta-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-top: 6px;
  }

  .play-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 16px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-contrast);
    font-size: 13.5px;
    font-weight: 600;
    transition: transform var(--fast) var(--ease);
  }

  .play-pill:active {
    transform: scale(0.96);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 28px;
    padding: 12px 12px 0;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .section-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 16px;
    padding: 0 12px;
  }

  h2 {
    padding: 0 12px;
    font-size: 20px;
    font-weight: 700;
  }

  .section-head h2 {
    padding: 0;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .chip {
    height: 32px;
    padding: 0 14px;
    border-radius: 999px;
    background: var(--surface-hover);
    font-size: 13.5px;
    font-weight: 500;
    transition:
      background-color var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }

  .chip:hover {
    background: var(--surface-active);
  }

  .chip[aria-selected="true"] {
    background: var(--text);
    color: var(--bg);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(172px, 1fr));
    gap: 12px;
    padding: 0 8px;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 12px;
    border-radius: var(--radius-card);
    text-align: left;
    transition: background-color var(--fast) var(--ease);
  }

  .card:not(.skeleton-card):hover,
  .card:not(.skeleton-card):focus-visible {
    background: var(--surface-hover);
  }

  .cover,
  .cover-skeleton {
    display: block;
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: 2px;
    border-radius: var(--radius-card);
  }

  .cover {
    box-shadow: 0 8px 20px rgb(0 0 0 / 0.25);
  }

  .card-title,
  .card-meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card-title {
    margin-top: 2px;
    font-size: 14.5px;
    font-weight: 650;
  }

  .card-meta {
    color: var(--text-muted);
    font-size: 12.5px;
  }

  .card-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    margin-top: 2px;
  }

  .badge-pill {
    display: inline-flex;
    align-items: center;
    width: fit-content;
    padding: 2px 8px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
    font-size: 11px;
    font-weight: 650;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 12px;
    padding: 10px 14px;
    border-radius: var(--radius-card);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    color: var(--text);
    font-size: 13px;
  }

  .notice :global(svg) {
    flex: none;
    color: var(--danger);
    font-size: 18px;
  }

  .idle {
    padding: 12px;
    color: var(--text-muted);
  }

  .idle h3 {
    color: var(--text);
    font-size: 18px;
    font-weight: 650;
    margin-bottom: 6px;
  }

  @media (max-width: 900px) {
    .hero {
      padding: 24px 16px 12px;
    }

    .hero-content {
      gap: 14px;
      align-items: center;
    }

    .hero-content :global(.artwork) {
      width: 96px !important;
      height: 96px !important;
    }

    .grid {
      grid-template-columns: repeat(auto-fill, minmax(144px, 1fr));
      gap: 8px;
      padding: 0 4px;
    }

    .card {
      padding: 8px;
    }
  }
</style>
