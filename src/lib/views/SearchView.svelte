<script lang="ts">
  import WarningCircle from "phosphor-svelte/lib/WarningCircle";
  import Artwork from "$lib/components/Artwork.svelte";
  import PlayPauseIcon from "$lib/components/PlayPauseIcon.svelte";
  import ProviderBadge from "$lib/components/ProviderBadge.svelte";
  import TrackList from "$lib/components/TrackList.svelte";
  import { format, i18n } from "$lib/i18n/index.svelte";
  import { matchLocalPlaylists, mergeOnlinePlaylists } from "$lib/playlists";
  import { library } from "$lib/state/library.svelte";
  import { nav } from "$lib/state/nav.svelte";
  import { player } from "$lib/state/player.svelte";
  import { search, SEARCH_PROVIDERS, type SearchProvider } from "$lib/state/search.svelte";
  import { trackKey, type Artist, type PlaylistSummary, type SavedCollection } from "$lib/types";

  type ProviderFilter = "all" | SearchProvider;
  type KindFilter = "all" | "tracks" | "artists" | "playlists";
  const KIND_FILTERS: readonly KindFilter[] = ["all", "tracks", "artists", "playlists"];
  const SKELETON_ROWS = 8;

  let filter = $state<ProviderFilter>("all");
  let kind = $state<KindFilter>("all");

  /** Alternates providers so both services are visible at the top of "All". */
  function interleave<T>(a: T[], b: T[]): T[] {
    const merged: T[] = [];
    for (let i = 0; i < Math.max(a.length, b.length); i++) {
      if (i < a.length) merged.push(a[i]);
      if (i < b.length) merged.push(b[i]);
    }
    return merged;
  }

  const results = $derived(search.results);
  const tracks = $derived.by(() => {
    const youtube = results.youtube?.tracks ?? [];
    const soundcloud = results.soundcloud?.tracks ?? [];
    if (filter === "all") return interleave(youtube, soundcloud);
    return filter === "youtube" ? youtube : soundcloud;
  });
  const artists = $derived.by(() => {
    const youtube = results.youtube?.artists ?? [];
    const soundcloud = results.soundcloud?.artists ?? [];
    const list = filter === "all" ? interleave(youtube, soundcloud) : filter === "youtube" ? youtube : soundcloud;
    const seen = new Set<string>();
    return list.filter((artist) => {
      const key = `${artist.provider}:${artist.id}`;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  });
  const onlinePlaylists = $derived.by(() => {
    const youtube = results.youtube?.playlists ?? [];
    const soundcloud = results.soundcloud?.playlists ?? [];
    if (filter === "all") return mergeOnlinePlaylists(youtube, soundcloud);
    return filter === "youtube" ? mergeOnlinePlaylists(youtube, []) : mergeOnlinePlaylists(soundcloud, []);
  });
  const localPlaylists = $derived.by(() => {
    const query = search.resultsFor || search.query;
    const matched = matchLocalPlaylists(library.collections, query);
    if (filter === "all") return matched;
    return matched.filter((collection) => collection.provider === filter);
  });
  const hasPlaylists = $derived(localPlaylists.length > 0 || onlinePlaylists.length > 0);
  const lead = $derived.by(() => {
    if (kind !== "all") return undefined;
    const query = search.resultsFor.trim().toLocaleLowerCase();
    if (query === "") return undefined;
    return artists.find((artist) => artist.name.toLocaleLowerCase() === query);
  });
  const moreArtists = $derived(artists.filter((artist) => artist !== lead));
  const shownProviders = $derived(filter === "all" ? SEARCH_PROVIDERS : [filter]);
  const waiting = $derived(shownProviders.some((p) => search.pending[p]));
  const top = $derived(kind === "all" && filter === "all" ? tracks[0] : undefined);
  const listed = $derived(kind === "tracks" ? tracks : lead ? tracks : top ? tracks.slice(1) : tracks);

  function openArtist(artist: Artist) {
    nav.go({ name: "artist", provider: artist.provider, id: artist.id });
  }

  function openPlaylist(playlist: PlaylistSummary) {
    nav.go({ name: "release", provider: playlist.provider, id: playlist.id });
  }

  function openLocalPlaylist(collection: SavedCollection) {
    nav.go({ name: "collection", id: collection.id });
  }

  function playlistMeta(playlist: PlaylistSummary): string {
    const parts: string[] = [];
    if (playlist.owner) parts.push(playlist.owner);
    if (playlist.trackCount !== null && playlist.trackCount > 0) {
      parts.push(i18n.plural(i18n.t.plural.tracks, playlist.trackCount));
    }
    return parts.join(" · ") || i18n.t.search.playlist;
  }

  function localArtwork(collection: SavedCollection): string | null {
    return collection.customArtwork ?? collection.artwork ?? collection.tracks[0]?.artwork ?? null;
  }

  const failures = $derived(shownProviders.filter((p) => results[p]?.error));
  const hasVisibleResults = $derived.by(() => {
    if (kind === "tracks") return tracks.length > 0;
    if (kind === "artists") return artists.length > 0;
    if (kind === "playlists") return hasPlaylists;
    return tracks.length > 0 || artists.length > 0 || hasPlaylists;
  });
  const showSkeleton = $derived(!hasVisibleResults && waiting);
  const topPlaying = $derived(
    top !== undefined && player.status === "playing" && player.current !== null && trackKey(player.current) === trackKey(top),
  );

  function playTop() {
    if (!top) return;
    if (topPlaying) player.toggle();
    else player.playTracks(tracks, 0);
  }

  function filterLabel(value: ProviderFilter): string {
    return value === "all" ? i18n.t.search.all : i18n.t.providers[value];
  }

  function kindLabel(value: KindFilter): string {
    if (value === "tracks") return i18n.t.search.tracks;
    if (value === "artists") return i18n.t.search.artists;
    if (value === "playlists") return i18n.t.search.playlists;
    return i18n.t.search.all;
  }
</script>

<div class="search-view">
  {#if search.query.trim() === ""}
    <div class="idle">
      <h1>{i18n.t.search.idleTitle}</h1>
      <p>{i18n.t.search.idleBody}</p>
      <div class="providers">
        <ProviderBadge provider="youtube" />
        <ProviderBadge provider="soundcloud" />
      </div>
    </div>
  {:else}
    <div class="filter-bars">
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
      <div class="filters kind-filters" role="tablist">
        {#each KIND_FILTERS as value (value)}
          <button
            class="chip secondary"
            role="tab"
            aria-selected={kind === value}
            onclick={() => (kind = value)}
          >
            {kindLabel(value)}
          </button>
        {/each}
      </div>
    </div>

    {#each failures as provider (provider)}
      <p class="notice">
        <WarningCircle weight="fill" />
        {format(i18n.t.search.providerError, { provider: i18n.t.providers[provider], error: results[provider]?.error ?? "" })}
      </p>
    {/each}

    {#if showSkeleton}
      <div class="skeletons" aria-busy="true">
        {#each { length: SKELETON_ROWS } as _, i (i)}
          <div class="skeleton-row">
            <span class="skeleton" style:width="44px" style:height="44px"></span>
            <span class="skeleton-lines">
              <span class="skeleton" style:width="{40 + ((i * 17) % 35)}%" style:height="12px"></span>
              <span class="skeleton" style:width="{20 + ((i * 11) % 20)}%" style:height="10px"></span>
            </span>
          </div>
        {/each}
      </div>
    {:else if search.hasAny && !hasVisibleResults && failures.length === 0 && !waiting}
      <div class="idle">
        <h1>{format(i18n.t.search.noResults, { query: search.resultsFor })}</h1>
        <p>{i18n.t.search.noResultsHint}</p>
      </div>
    {:else if hasVisibleResults}
      <div class="results" class:stale={search.resultsFor !== search.query.trim()}>
        {#if kind === "all" && lead}
          <section class="top">
            <h2>{i18n.t.search.topResult}</h2>
            <button class="top-card artist-card" onclick={() => openArtist(lead)}>
              <Artwork src={lead.artwork} size="96px" radius="999px" eager />
              <div class="top-text">
                <span class="top-title">{lead.name}</span>
                <span class="top-artists">{i18n.t.search.artist}</span>
              </div>
            </button>
          </section>
        {/if}

        {#if (kind === "all" && moreArtists.length > 0) || (kind === "artists" && artists.length > 0)}
          {@const shownArtists = kind === "artists" ? artists : moreArtists}
          <section>
            <h2>{i18n.t.search.artists}</h2>
            <div class:artist-grid={kind === "artists"} class:artist-row={kind !== "artists"}>
              {#each shownArtists as artist (`${artist.provider}:${artist.id}`)}
                <button class="artist-chip" onclick={() => openArtist(artist)}>
                  <Artwork src={artist.artwork} size={kind === "artists" ? "112px" : "72px"} radius="999px" />
                  <span>{artist.name}</span>
                  <span class="artist-kind">{i18n.t.search.artist}</span>
                </button>
              {/each}
            </div>
          </section>
        {/if}

        {#if (kind === "all" || kind === "playlists") && hasPlaylists}
          <section>
            <div class="section-head">
              <h2>{i18n.t.search.playlists}</h2>
              {#if kind === "all" && localPlaylists.length + onlinePlaylists.length > 4}
                <button class="show-all" onclick={() => (kind = "playlists")}>{i18n.t.search.showAll}</button>
              {/if}
            </div>
            <div class:playlist-grid={kind === "playlists"} class:playlist-row={kind !== "playlists"}>
              {#each localPlaylists as collection (`local:${collection.id}`)}
                <button class="playlist-card" onclick={() => openLocalPlaylist(collection)}>
                  <span class="cover">
                    <Artwork src={localArtwork(collection)} size="100%" radius="var(--radius-card)" />
                  </span>
                  <span class="playlist-title">{collection.name}</span>
                  <span class="playlist-meta">{i18n.plural(i18n.t.plural.tracks, collection.tracks.length)}</span>
                  <span class="library-tag">{i18n.t.search.inLibrary}</span>
                </button>
              {/each}
              {#each onlinePlaylists as playlist (`${playlist.provider}:${playlist.id}`)}
                <button class="playlist-card" onclick={() => openPlaylist(playlist)}>
                  <span class="cover">
                    <Artwork src={playlist.artwork} size="100%" radius="var(--radius-card)" />
                  </span>
                  <span class="playlist-title">{playlist.name}</span>
                  <span class="playlist-meta">{playlistMeta(playlist)}</span>
                  <ProviderBadge provider={playlist.provider} />
                </button>
              {/each}
            </div>
          </section>
        {/if}

        {#if kind === "all" && top && !lead}
          <section class="top">
            <h2>{i18n.t.search.topResult}</h2>
            <div class="top-card">
              <Artwork src={top.artwork} size="96px" radius="var(--radius-card)" eager />
              <div class="top-text">
                <span class="top-title">{top.title}</span>
                <span class="top-artists">{top.artists.join(", ")}</span>
                <ProviderBadge provider={top.provider} />
              </div>
              <button class="top-play" aria-label={topPlaying ? i18n.t.player.pause : i18n.t.player.play} onclick={playTop}>
                <PlayPauseIcon playing={topPlaying} />
              </button>
            </div>
          </section>
        {/if}

        {#if (kind === "all" || kind === "tracks") && listed.length > 0}
          <section>
            <h2>{i18n.t.search.tracks}</h2>
            <TrackList tracks={listed} showHeader={false} />
          </section>
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .search-view {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 20px 12px 40px;
  }

  .idle {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 24px 12px;
  }

  .idle h1 {
    font-size: 24px;
    font-weight: 700;
  }

  .idle p {
    color: var(--text-muted);
  }

  .providers {
    display: flex;
    gap: 16px;
    margin-top: 8px;
  }

  .filter-bars {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 16px;
    padding: 0 12px;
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

  .chip.secondary[aria-selected="true"] {
    background: var(--accent);
    color: var(--accent-contrast);
  }

  .section-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    padding-right: 12px;
  }

  .show-all {
    color: var(--text-muted);
    font-size: 13px;
    font-weight: 600;
    transition: color var(--fast) var(--ease);
  }

  .show-all:hover {
    color: var(--text);
  }

  .artist-row {
    display: flex;
    gap: 16px;
    overflow-x: auto;
    padding: 0 12px 4px;
  }

  .artist-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
    gap: 16px;
    padding: 0 12px;
  }

  .artist-chip {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 96px;
    flex: none;
    text-align: center;
  }

  .artist-grid .artist-chip {
    width: auto;
  }

  .artist-chip span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 650;
  }

  .artist-kind {
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 500;
  }

  .artist-card {
    width: 100%;
    text-align: left;
  }

  .playlist-row {
    display: flex;
    gap: 14px;
    overflow-x: auto;
    padding: 0 12px 6px;
  }

  .playlist-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: 12px;
    padding: 0 8px;
  }

  .playlist-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 172px;
    flex: none;
    padding: 12px;
    border-radius: var(--radius-card);
    text-align: left;
    transition: background-color var(--fast) var(--ease);
  }

  .playlist-grid .playlist-card {
    width: auto;
  }

  .playlist-card:hover,
  .playlist-card:focus-visible {
    background: var(--surface-hover);
  }

  .cover {
    display: block;
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: 2px;
    border-radius: var(--radius-card);
    box-shadow: 0 8px 20px rgb(0 0 0 / 0.25);
  }

  .playlist-title,
  .playlist-meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .playlist-title {
    margin-top: 2px;
    font-size: 14.5px;
    font-weight: 650;
  }

  .playlist-meta {
    color: var(--text-muted);
    font-size: 12.5px;
  }

  .library-tag {
    color: var(--accent);
    font-size: 11.5px;
    font-weight: 600;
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

  .results {
    display: flex;
    flex-direction: column;
    gap: 24px;
    transition: opacity var(--base) var(--ease);
  }

  .results.stale {
    opacity: 0.55;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  h2 {
    padding: 0 12px;
    font-size: 22px;
    font-weight: 700;
  }

  .top-card {
    position: relative;
    display: flex;
    align-items: center;
    gap: 20px;
    max-width: 560px;
    margin: 0 12px;
    padding: 20px;
    border-radius: var(--radius-card);
    background: var(--surface-raised);
    transition: background-color var(--base) var(--ease);
  }

  .top-card:hover {
    background: var(--surface-hover);
  }

  .top-text {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .top-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 24px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .top-artists {
    color: var(--text-muted);
  }

  .top-play {
    position: absolute;
    right: 20px;
    bottom: 20px;
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-contrast);
    font-size: 20px;
    box-shadow: 0 8px 20px rgb(0 0 0 / 0.3);
    opacity: 0;
    transition:
      opacity var(--base) var(--ease),
      transform var(--fast) var(--ease);
  }

  .top-card:hover .top-play,
  .top-play:focus-visible {
    opacity: 1;
  }

  .top-play:active {
    transform: scale(0.94);
  }

  .skeletons {
    display: flex;
    flex-direction: column;
  }

  .skeleton-row {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 64px;
    padding: 0 12px 0 68px;
  }

  .skeleton-lines {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  @media (max-width: 900px) {
    .filter-bars {
      padding: 0 6px;
    }

    .playlist-grid {
      grid-template-columns: repeat(auto-fill, minmax(144px, 1fr));
      gap: 8px;
      padding: 0 4px;
    }

    .playlist-card {
      width: 152px;
      padding: 8px;
    }
  }
</style>
