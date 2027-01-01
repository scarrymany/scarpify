<script lang="ts">
  import { onMount } from "svelte";
  import CaretDown from "phosphor-svelte/lib/CaretDown";
  import Copy from "phosphor-svelte/lib/Copy";
  import PlayPauseIcon from "./PlayPauseIcon.svelte";
  import Slider from "./Slider.svelte";
  import { api, errorMessage } from "$lib/api";
  import { formatDuration, i18n } from "$lib/i18n/index.svelte";
  import { activeRow, lyricLines, type LyricRow } from "$lib/lyrics";
  import { isAndroid } from "$lib/platform";
  import { player } from "$lib/state/player.svelte";
  import { settings } from "$lib/state/settings.svelte";
  import { toasts } from "$lib/state/toasts.svelte";
  import { trackKey } from "$lib/types";

  interface Props {
    onclose: () => void;
  }

  let { onclose }: Props = $props();

  let rows = $state<LyricRow[]>([]);
  let synced = $state(false);
  let instrumental = $state(false);
  let loading = $state(false);
  let failed = $state(false);
  let full = $state(false);
  let tint = $state("var(--bg)");
  let scroller = $state<HTMLElement | null>(null);

  const track = $derived(player.current);
  const active = $derived(synced ? activeRow(rows, player.positionMs) : -1);
  const preview = $derived.by(() => {
    if (rows.length === 0) return [];
    const center = active < 0 ? 0 : active;
    const start = Math.max(0, center - 2);
    return rows.slice(start, start + 5);
  });

  $effect(() => {
    const current = track;
    if (!current) return;
    const key = trackKey(current);
    loading = true;
    failed = false;
    rows = [];
    synced = false;
    instrumental = false;
    void api
      .lyricsFor(current)
      .then((payload) => {
        if (!track || trackKey(track) !== key) return;
        instrumental = payload.instrumental;
        const parsed = lyricLines(payload.synced, payload.plain);
        rows = parsed.rows;
        synced = parsed.synced;
      })
      .catch(() => {
        if (track && trackKey(track) === key) failed = true;
      })
      .finally(() => {
        if (track && trackKey(track) === key) loading = false;
      });
    void tintFrom(current.artwork);
  });

  $effect(() => {
    if (!full || active < 0) return;
    const node = scroller?.querySelector<HTMLElement>(`[data-row="${active}"]`);
    node?.scrollIntoView({ block: "start", behavior: settings.animations ? "smooth" : "auto" });
  });

  onMount(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (full) full = false;
        else onclose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  async function tintFrom(artwork: string | null) {
    tint = "var(--bg)";
    if (!artwork) return;
    try {
      const image = new Image();
      image.crossOrigin = "anonymous";
      await new Promise<void>((resolve, reject) => {
        image.onload = () => resolve();
        image.onerror = () => reject(new Error("cover"));
        image.src = artwork;
      });
      const canvas = document.createElement("canvas");
      canvas.width = 8;
      canvas.height = 8;
      const context = canvas.getContext("2d");
      if (!context) return;
      context.drawImage(image, 0, 0, 8, 8);
      const data = context.getImageData(0, 0, 8, 8).data;
      let r = 0;
      let g = 0;
      let b = 0;
      const pixels = data.length / 4;
      for (let i = 0; i < data.length; i += 4) {
        r += data[i];
        g += data[i + 1];
        b += data[i + 2];
      }
      tint = `rgb(${Math.round(r / pixels)} ${Math.round(g / pixels)} ${Math.round(b / pixels)})`;
    } catch {
      tint = "var(--bg)";
    }
  }

  function seek(row: LyricRow) {
    if (!synced || row.timeMs < 0 || player.status === "loading") return;
    player.seek(row.timeMs);
  }

  async function copyLyrics() {
    const text = rows.map((row) => (row.gap ? "" : row.text)).join("\n").trim();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      toasts.show(i18n.t.lyrics.copied);
    } catch (error) {
      toasts.error(errorMessage(error));
    }
  }
</script>

<div class="backdrop" onclick={onclose} aria-hidden="true"></div>
<div
  class="lyrics"
  class:full
  class:phone={isAndroid}
  style:--cover-tint={tint}
  role="dialog"
  aria-modal="true"
  aria-label={i18n.t.lyrics.title}
>
  {#if !full}
    <div class="card">
      <h2>{i18n.t.lyrics.preview}</h2>
      {#if loading}
        <p class="muted">{i18n.t.lyrics.loading}</p>
      {:else if instrumental}
        <p class="muted">{i18n.t.lyrics.instrumental}</p>
      {:else if rows.length === 0}
        <p class="muted">{failed ? i18n.t.lyrics.none : i18n.t.lyrics.none}</p>
      {:else}
        <ol>
          {#each preview as row, index (row.timeMs + ":" + index)}
            {@const on = synced && row.timeMs === rows[active]?.timeMs && row.text === rows[active]?.text}
            <li class:on class:gap={row.gap}>{row.text}</li>
          {/each}
        </ol>
      {/if}
      {#if rows.length > 0}
        <button class="show" onclick={() => (full = true)}>{i18n.t.lyrics.show}</button>
      {/if}
    </div>
  {:else}
    <header>
      <button class="icon" aria-label={i18n.t.lyrics.back} onclick={() => (full = false)}><CaretDown /></button>
      <div class="who">
        <strong>{track?.title}</strong>
        <span>{track?.artists.join(", ")}</span>
      </div>
    </header>
    <div class="sheet" bind:this={scroller}>
      {#if instrumental || rows.length === 0}
        <p class="empty">{instrumental ? i18n.t.lyrics.instrumental : i18n.t.lyrics.none}</p>
      {:else}
        <ol>
          {#each rows as row, index (row.timeMs + ":" + index + row.text)}
            <li
              data-row={index}
              class:on={index === active}
              class:gap={row.gap}
            >
              <button type="button" disabled={!synced} onclick={() => seek(row)}>{row.text}</button>
            </li>
          {/each}
        </ol>
      {/if}
    </div>
    <footer>
      <button class="icon" aria-label={i18n.t.lyrics.share} onclick={copyLyrics}><Copy /></button>
      <div class="transport">
        <span>{formatDuration(player.positionMs)}</span>
        <Slider
          value={player.positionMs}
          max={player.durationMs}
          step={1000}
          label={i18n.t.track.duration}
          disabled={!track || player.durationMs === 0 || player.status === "loading"}
          flowing={player.status === "playing"}
          oncommit={(value) => player.seek(value)}
        />
        <span>{formatDuration(track?.durationMs)}</span>
      </div>
      <button class="play" aria-label={player.status === "playing" ? i18n.t.player.pause : i18n.t.player.play} onclick={() => player.toggle()}>
        <PlayPauseIcon playing={player.status === "playing"} />
      </button>
    </footer>
  {/if}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--layer-dialog);
    background: rgb(0 0 0 / 0.45);
  }

  .lyrics {
    position: fixed;
    z-index: var(--layer-dialog);
    right: 16px;
    bottom: calc(var(--playerbar-height) + 16px);
    width: min(420px, calc(100vw - 32px));
    max-height: min(70vh, 640px);
    overflow: hidden;
    border-radius: 28px;
    background: color-mix(in srgb, var(--cover-tint) 55%, #151518);
    color: white;
    box-shadow: var(--shadow);
  }

  .lyrics.full, .lyrics.phone.full {
    inset: 8px;
    width: auto;
    max-height: none;
    display: flex;
    flex-direction: column;
    background:
      linear-gradient(180deg, color-mix(in srgb, var(--cover-tint) 70%, #151518), #151518 42%);
  }

  .card { padding: 22px 22px 18px; }
  h2 { font-size: 13px; font-weight: 650; letter-spacing: 0.01em; }
  .muted, .empty { margin-top: 28px; color: rgb(255 255 255 / 0.62); text-align: center; }
  .card ol, .sheet ol { list-style: none; margin: 18px 0 0; padding: 0; }
  .card li { margin: 8px 0; color: rgb(255 255 255 / 0.38); font-size: 18px; font-weight: 650; line-height: 1.25; }
  .card li.on { color: white; font-size: 22px; }
  .show {
    display: block;
    width: 100%;
    margin-top: 18px;
    border: 0;
    border-radius: 999px;
    padding: 12px 16px;
    background: white;
    color: #151518;
    font: inherit;
    font-weight: 700;
    cursor: pointer;
  }

  header, footer {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 16px 18px;
  }
  .who { flex: 1; min-width: 0; text-align: center; }
  .who strong, .who span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .who span { color: rgb(255 255 255 / 0.7); font-size: 13px; }
  .icon, .play {
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: white;
    cursor: pointer;
  }
  .play {
    width: 64px;
    height: 64px;
    margin: 0 auto 12px;
    border-radius: 999px;
    background: white;
    color: #151518;
  }
  .sheet { flex: 1; overflow: auto; padding: 8vh 8vw 18vh; }
  .sheet li { scroll-margin-top: 28vh; }
  .sheet button {
    width: 100%;
    border: 0;
    background: transparent;
    color: rgb(255 255 255 / 0.45);
    font: inherit;
    font-size: clamp(22px, 4vw, 34px);
    font-weight: 700;
    line-height: 1.25;
    text-align: left;
    cursor: pointer;
  }
  .sheet li.on button { color: white; font-size: clamp(28px, 5vw, 42px); }
  .sheet button:disabled { cursor: default; }
  .transport { display: flex; align-items: center; gap: 10px; flex: 1; }
  .transport span { font-variant-numeric: tabular-nums; font-size: 12px; color: rgb(255 255 255 / 0.75); }
  footer { flex-wrap: wrap; }
  @media (max-width: 900px) {
    .lyrics { left: 8px; right: 8px; width: auto; bottom: calc(var(--playerbar-height) + 12px); }
  }
</style>
