<script lang="ts">
  import { onMount } from "svelte";
  import Shuffle from "phosphor-svelte/lib/Shuffle";
  import Artwork from "$lib/components/Artwork.svelte";
  import PlayPauseIcon from "$lib/components/PlayPauseIcon.svelte";
  import TrackList from "$lib/components/TrackList.svelte";
  import { api, errorMessage } from "$lib/api";
  import { format, i18n } from "$lib/i18n/index.svelte";
import { nav } from "$lib/state/nav.svelte";
import { player } from "$lib/state/player.svelte";
import { trackKey, type Artist, type ArtistPage, type Provider, type ReleaseRef } from "$lib/types";

  interface Props {
    provider: Provider;
    id: string;
  }

  let { provider, id }: Props = $props();

  let page = $state<ArtistPage | null>(null);
  let error = $state<string | null>(null);
  let bioOpen = $state(false);

  const t = $derived(i18n.t);
  const playable = $derived(page ? (page.songs.length > 0 ? page.songs : page.popular) : []);
  const keys = $derived(new Set(playable.map(trackKey)));
  const playingHere = $derived(
    player.status === "playing" && player.current !== null && keys.has(trackKey(player.current)),
  );

  onMount(() => {
    let current = true;
    api.artistPage(provider, id).then(
      (next) => {
        if (current) page = next;
      },
      (err) => {
        if (!current) return;
        error = errorMessage(err);
      },
    );
    return () => {
      current = false;
    };
  });

  function play() {
    if (playable.length === 0) return;
    if (playingHere) {
      player.toggle();
      return;
    }
    player.playTracks(playable);
  }

  function shufflePlay() {
    if (playable.length === 0) return;
    if (!player.shuffle) player.toggleShuffle();
    player.playTracks(playable, Math.floor(Math.random() * playable.length));
  }

  function openArtist(artist: Artist) {
    nav.go({ name: "artist", provider: artist.provider, id: artist.id });
  }

  function openRelease(release: ReleaseRef) {
    nav.go({ name: "release", provider, id: release.id });
  }

  function kindLabel(kind: string): string {
    if (kind === "ep") return t.artist.ep;
    if (kind === "single") return t.artist.single;
    if (kind === "playlist") return t.artist.playlist;
    return t.artist.album;
  }
</script>

<div class="artist">
  {#if error}
    <div class="idle">
      <h1>{t.artist.missing}</h1>
      <p>{error}</p>
    </div>
  {:else if !page}
    <div class="idle" aria-busy="true">
      <p>{t.artist.loading}</p>
    </div>
  {:else}
    <header class="hero">
      {#if page.header}
        <img class="backdrop" src={page.header} alt="" aria-hidden="true" referrerpolicy="no-referrer" />
      {/if}
      <div class="hero-content">
        <Artwork src={page.artist.artwork ?? page.header} size="168px" radius="999px" eager />
        <div class="info">
          <span class="kind">{t.search.artist}</span>
          <h1>{page.artist.name}</h1>
        </div>
      </div>
    </header>

    <div class="actions">
      <button class="play" aria-label={playingHere ? t.player.pause : t.artist.play} disabled={playable.length === 0} onclick={play}>
        <PlayPauseIcon playing={playingHere} />
      </button>
      <button class="icon-button large" aria-label={t.artist.shuffle} title={t.artist.shuffle} disabled={playable.length === 0} onclick={shufflePlay}>
        <Shuffle />
      </button>
    </div>

    {#if page.popular.length > 0}
      <section>
        <h2>{t.artist.popular}</h2>
        <TrackList tracks={page.popular} showHeader={false} />
      </section>
    {/if}

    {#if page.releases.length > 0}
      <section>
        <h2>{t.artist.releases}</h2>
        <div class="scroller">
          {#each page.releases as release (release.id)}
            <button class="card" onclick={() => openRelease(release)}>
              <Artwork src={release.artwork} size="148px" radius="var(--radius-card)" />
              <span class="card-title">{release.name}</span>
              <span class="card-meta">{kindLabel(release.kind)}{release.year ? ` · ${release.year}` : ""}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}

    {#if page.songs.length > page.popular.length}
      <section>
        <h2>{t.artist.songs}</h2>
        <TrackList tracks={page.songs} showHeader={false} />
      </section>
    {/if}

    {#if page.featuring.length > 0}
      <section>
        <h2>{format(t.artist.featuring, { name: page.artist.name })}</h2>
        <div class="scroller">
          {#each page.featuring as playlist (playlist.id)}
            <button class="card" onclick={() => openRelease(playlist)}>
              <Artwork src={playlist.artwork} size="148px" radius="var(--radius-card)" />
              <span class="card-title">{playlist.name}</span>
              <span class="card-meta">{t.artist.playlist}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}

    {#if page.description}
      <section class="about">
        <h2>{t.artist.about}</h2>
        <p class:clamped={!bioOpen}>{page.description}</p>
        <button class="more" onclick={() => (bioOpen = !bioOpen)}>{bioOpen ? t.artist.less : t.artist.more}</button>
      </section>
    {/if}

    {#if page.similar.length > 0}
      <section>
        <h2>{t.artist.similar}</h2>
        <div class="scroller">
          {#each page.similar as artist (artist.provider + artist.id)}
            <button class="card person" onclick={() => openArtist(artist)}>
              <Artwork src={artist.artwork} size="148px" radius="999px" />
              <span class="card-title">{artist.name}</span>
              <span class="card-meta">{t.search.artist}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}
  {/if}
</div>

<style>
  .artist { display: flex; flex-direction: column; gap: 28px; padding-bottom: 48px; }
  .idle { padding: 32px 24px; }
  .idle h1 { font-size: 24px; font-weight: 700; }
  .idle p { margin-top: 8px; color: var(--text-muted); }
  .hero { position: relative; overflow: hidden; padding: 48px 24px 8px; }
  .backdrop {
    position: absolute; inset: -40px; width: calc(100% + 80px); height: calc(100% + 80px);
    object-fit: cover; filter: blur(60px) saturate(1.4); opacity: 0.45; pointer-events: none;
  }
  .hero::after {
    content: ""; position: absolute; inset: 0;
    background: linear-gradient(to bottom, transparent 20%, var(--surface)); pointer-events: none;
  }
  .hero-content { position: relative; z-index: 1; display: flex; align-items: flex-end; gap: 20px; }
  .info { min-width: 0; }
  .kind { color: var(--text-muted); font-size: 13px; font-weight: 600; }
  h1 { font-size: clamp(32px, 5vw, 56px); font-weight: 750; letter-spacing: -0.03em; overflow-wrap: anywhere; }
  h2 { margin: 0 24px 12px; font-size: 20px; font-weight: 700; }
  .actions { display: flex; align-items: center; gap: 12px; padding: 0 24px; }
  .play {
    display: grid; place-items: center; width: 56px; height: 56px; border-radius: 999px;
    background: var(--accent); color: var(--accent-contrast); font-size: 22px;
  }
  .play:active:not(:disabled) { transform: scale(0.96); }
  .scroller { display: flex; gap: 16px; overflow-x: auto; padding: 0 24px 4px; }
  .card { display: flex; flex-direction: column; gap: 8px; width: 148px; flex: none; text-align: left; }
  .person { align-items: center; text-align: center; }
  .card-title { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card-meta { color: var(--text-muted); font-size: 13px; }
  .about { padding: 0 24px; max-width: 70ch; }
  .about p { color: var(--text-muted); line-height: 1.55; white-space: pre-wrap; }
  .about p.clamped { display: -webkit-box; line-clamp: 4; -webkit-line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .more { margin-top: 8px; color: var(--text); font-weight: 650; }
  @media (max-width: 900px) {
    .hero { padding: 28px 16px 4px; }
    .hero-content { gap: 14px; }
    .hero-content :global(.artwork) { width: 112px !important; height: 112px !important; }
    h2, .actions, .scroller, .about { margin-left: 0; padding-left: 16px; padding-right: 16px; }
    h2 { margin-right: 16px; }
  }
</style>
