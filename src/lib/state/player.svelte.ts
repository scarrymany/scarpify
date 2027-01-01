import { supportsDiscordPresence } from "$lib/platform";
import { api, errorMessage, onPlayerEvent, type MediaControl } from "$lib/api";
import { format, i18n } from "$lib/i18n/index.svelte";
import { RADIO_LOW, takeSimilar } from "$lib/radio";
import { trackKey, type PlaybackTransfer, type PlayerEvent, type Track } from "$lib/types";
import { library } from "./library.svelte";
import { settings } from "./settings.svelte";
import { load, save } from "./storage";
import { toasts } from "./toasts.svelte";

export type Status = "idle" | "loading" | "playing" | "paused";
export type RepeatMode = import("$lib/types").RepeatMode;

/** Pressing "previous" after this point restarts the track instead. */
const RESTART_THRESHOLD_MS = 3000;
const DEFAULT_VOLUME = 0.7;
/** Hover must rest this long before a stream is resolved, so scrolling does not fire requests. */
const PREFETCH_DELAY_MS = 180;
/** Slightly shorter than the backend stream cache, so a repeat hover refreshes in time. */
const PREFETCH_TTL_MS = 8 * 60 * 1000;

function shuffled<T>(items: T[]): T[] {
  const result = [...items];
  for (let i = result.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [result[i], result[j]] = [result[j], result[i]];
  }
  return result;
}

class Player {
  queue = $state<Track[]>([]);
  index = $state(-1);
  status = $state<Status>("idle");
  positionMs = $state(0);
  volume = $state(load("volume", DEFAULT_VOLUME));
  muted = $state(false);
  shuffle = $state(false);
  repeat = $state<RepeatMode>("off");

  current = $derived(this.queue[this.index] ?? null);
  upcoming = $derived(this.queue.slice(this.index + 1));
  durationMs = $derived(this.current?.durationMs ?? 0);

  /** Queue order before shuffling, restored when shuffle is turned off. */
  #ordered: Track[] = [];
  /** Guards against a slow load finishing after the user already picked another track. */
  #loadId = 0;
  /** Whether the engine holds a decoded track that `resume` can continue. */
  #engineLoaded = false;
  #restorePosition = 0;
  /** Set for a handoff that should land paused instead of continuing out loud. */
  #pauseWhenReady = false;
  #prefetchTimer: ReturnType<typeof setTimeout> | undefined;
  #radioBusy = false;
  #prefetchedAt = new Map<string, number>();

  async init(): Promise<void> {
    const saved = load<{ queue?: Track[]; index?: number; positionMs?: number } | null>("playback", null);
    if (saved && Array.isArray(saved.queue) && saved.queue.length > 0 && saved.queue.every((t) =>
      t && typeof t.id === "string" && typeof t.title === "string" && ["youtube", "soundcloud", "spotify"].includes(t.provider) &&
      Array.isArray(t.artists) && t.artists.every((a) => typeof a === "string") &&
      (t.durationMs === null || (typeof t.durationMs === "number" && Number.isFinite(t.durationMs) && t.durationMs >= 0))
    ) && Number.isInteger(saved.index) && saved.index! >= 0 && saved.index! < saved.queue.length) {
      this.queue = saved.queue;
      this.#ordered = [...saved.queue];
      this.index = saved.index!;
      this.status = "paused";
      this.#restorePosition = typeof saved.positionMs === "number" && Number.isFinite(saved.positionMs) ? Math.max(0, saved.positionMs) : 0;
      this.#setPosition(this.#restorePosition);
    }
    await onPlayerEvent((event) => this.#handle(event));
    await api.setVolume(this.#effectiveVolume());
  }

  persistSession(): void {
    save("playback", { queue: this.queue, index: this.index, positionMs: this.positionMs });
  }

  /**
   * Tells Discord and the Windows media session what is playing. Discord shows the track
   * only while it plays, like Spotify; the media session keeps a paused track.
   */
  #syncNowPlaying(): void {
    const track = this.current;
    const positionMs = Math.round(this.positionMs);
    const playing = this.status === "playing";
    void api.updateMediaSession(
      track
        ? {
            title: track.title,
            artists: track.artists,
            album: track.album,
            artwork: track.artwork,
            durationMs: track.durationMs,
            positionMs,
            playing,
          }
        : null,
    );
    if (!supportsDiscordPresence) return;
    if (!playing || !track) {
      void api.updatePresence(null);
      return;
    }
    void api.updatePresence({
      title: track.title,
      artists: track.artists,
      album: track.album,
      artwork: track.artwork,
      url: track.url,
      positionMs,
      durationMs: track.durationMs,
    });
  }

  /** Buttons pressed outside the window: media keys, the Windows flyout, overlays. */
  control(control: MediaControl): void {
    switch (control.action) {
      case "play":
        if (this.status !== "playing") this.toggle();
        break;
      case "pause":
        if (this.status === "playing") this.toggle();
        break;
      case "toggle":
        this.toggle();
        break;
      case "next":
        this.next();
        break;
      case "previous":
        this.previous();
        break;
      case "seek":
        this.seek(control.positionMs);
        break;
      case "seekBy":
        this.seek(this.positionMs + control.offsetMs);
        break;
    }
  }

  playTracks(tracks: Track[], startIndex = 0): void {
    if (!Number.isInteger(startIndex) || startIndex < 0 || startIndex >= tracks.length) return;
    this.#restorePosition = 0;
    const start = tracks[startIndex];
    this.#ordered = [...tracks];
    if (this.shuffle) {
      const rest = shuffled(tracks.filter((_, i) => i !== startIndex));
      this.queue = [start, ...rest];
      this.index = 0;
    } else {
      this.queue = [...tracks];
      this.index = startIndex;
    }
    void this.#load();
  }

  enqueue(track: Track): void {
    this.queue = [...this.queue, track];
    this.#ordered = [...this.#ordered, track];
    if (this.index < 0) {
      this.index = this.queue.length - 1;
      void this.#load();
    }
  }

  jumpTo(index: number): void {
    if (index < 0 || index >= this.queue.length) return;
    this.#restorePosition = 0;
    this.index = index;
    void this.#load();
  }

  /** Reorders tracks after the current one; indices are positions within `upcoming`. */
  moveUpcoming(from: number, to: number): void {
    const upcoming = [...this.upcoming];
    const [moved] = upcoming.splice(from, 1);
    if (!moved) return;
    upcoming.splice(to, 0, moved);
    this.queue = [...this.queue.slice(0, this.index + 1), ...upcoming];
    this.#ordered = [...this.queue];
  }

  shuffleUpcoming(): void {
    this.queue = [...this.queue.slice(0, this.index + 1), ...shuffled(this.upcoming)];
    this.#ordered = [...this.queue];
  }

  clearUpcoming(): void {
    this.queue = this.queue.slice(0, this.index + 1);
    this.#ordered = [...this.queue];
  }

  toggle(): void {
    if (this.status === "loading") return;
    if (this.status === "playing") void api.pause();
    else if (this.#engineLoaded) void api.resume();
    else if (this.current) void this.#load();
  }

  /**
   * Appends a short batch of tracks similar to the current one when Auto mode is on
   * and the queue is about to run out. Turning Auto mode off does not remove tracks.
   */
  extendRadio(): void {
    if (!settings.autoMode || this.#radioBusy || !this.current || this.upcoming.length >= RADIO_LOW) return;
    this.#radioBusy = true;
    const seedKey = trackKey(this.current);
    void api
      .similarTracks({ ...this.current })
      .then((found) => {
        if (!settings.autoMode || !this.current || trackKey(this.current) !== seedKey) return;
        const extra = takeSimilar(this.queue, found);
        if (extra.length === 0) return;
        this.queue = [...this.queue, ...extra];
        this.#ordered = [...this.#ordered, ...extra];
      })
      .catch(() => {
        // A failed lookup leaves the queue as it is.
      })
      .finally(() => {
        this.#radioBusy = false;
        if (settings.autoMode && this.current && trackKey(this.current) !== seedKey) this.extendRadio();
      });
  }

  next(): void {
    this.#restorePosition = 0;
    if (this.index + 1 < this.queue.length) {
      this.index += 1;
    } else if (this.repeat === "all" && this.queue.length > 0) {
      this.index = 0;
    } else {
      return;
    }
    void this.#load();
  }

  previous(): void {
    if (this.positionMs > RESTART_THRESHOLD_MS || this.index === 0) {
      this.seek(0);
      return;
    }
    this.#restorePosition = 0;
    this.index -= 1;
    void this.#load();
  }

  seek(positionMs: number): void {
    if (!this.current) return;
    const clamped = Math.max(0, Math.min(positionMs, this.durationMs || positionMs));
    this.#setPosition(clamped);
    void api.seek(clamped);
    if (this.status !== "loading") this.#syncNowPlaying();
  }

  setVolume(volume: number): void {
    this.volume = Math.max(0, Math.min(1, volume));
    this.muted = false;
    save("volume", this.volume);
    void api.setVolume(this.#effectiveVolume());
  }

  toggleMute(): void {
    this.muted = !this.muted;
    void api.setVolume(this.#effectiveVolume());
  }

  toggleShuffle(): void {
    this.shuffle = !this.shuffle;
    const current = this.current;
    if (!current) return;

    if (this.shuffle) {
      this.#ordered = [...this.queue];
      const rest = shuffled(this.queue.filter((_, i) => i !== this.index));
      this.queue = [current, ...rest];
      this.index = 0;
    } else {
      this.queue = [...this.#ordered];
      const key = trackKey(current);
      this.index = Math.max(0, this.#ordered.findIndex((t) => trackKey(t) === key));
    }
  }

  cycleRepeat(): void {
    this.repeat = this.repeat === "off" ? "all" : this.repeat === "all" ? "one" : "off";
  }

  /** Resolves a stream ahead of time; the backend caches it, so starting it is near instant. */
  prefetch(track: Track): void {
    const key = trackKey(track);
    const now = Date.now();
    if (now - (this.#prefetchedAt.get(key) ?? -Infinity) < PREFETCH_TTL_MS) return;
    this.#prefetchedAt.set(key, now);
    api.prefetch(track).catch(() => this.#prefetchedAt.delete(key));
  }

  prefetchSoon(track: Track): void {
    clearTimeout(this.#prefetchTimer);
    this.#prefetchTimer = setTimeout(() => this.prefetch(track), PREFETCH_DELAY_MS);
  }

  cancelPrefetch(): void {
    clearTimeout(this.#prefetchTimer);
  }

  /** Snapshot the desktop sends to a phone. */
  transfer(): PlaybackTransfer {
    return {
      queue: this.queue.map((track) => ({ ...track })),
      index: this.index,
      positionMs: Math.round(this.positionMs),
      status: this.status === "playing" ? "playing" : "paused",
      repeat: this.repeat,
      shuffle: this.shuffle,
    };
  }

  /** Continues a session received from the desktop app. */
  adoptTransfer(playback: PlaybackTransfer): void {
    if (!Array.isArray(playback.queue) || playback.queue.length === 0) return;
    if (!Number.isInteger(playback.index) || playback.index < 0 || playback.index >= playback.queue.length) return;
    this.#ordered = playback.queue.map((track) => ({ ...track }));
    this.queue = playback.queue.map((track) => ({ ...track }));
    this.index = playback.index;
    this.shuffle = Boolean(playback.shuffle);
    this.repeat = playback.repeat === "all" || playback.repeat === "one" ? playback.repeat : "off";
    this.#restorePosition = Number.isFinite(playback.positionMs) ? Math.max(0, Math.round(playback.positionMs)) : 0;
    void this.#load(playback.status !== "playing");
  }

  async #load(pauseWhenReady = false): Promise<void> {
    const track = this.current;
    if (!track) return;
    const loadId = ++this.#loadId;
    this.status = "loading";
    this.#engineLoaded = false;
    this.#pauseWhenReady = pauseWhenReady;
    this.#setPosition(this.#restorePosition);

    try {
      await api.play(track);
      if (loadId === this.#loadId) library.markPlayed(track);
    } catch (error) {
      if (loadId !== this.#loadId) return;
      this.status = "paused";
      toasts.error(format(i18n.t.errors.playback, { title: track.title, error: errorMessage(error) }));
    }
  }

  #handle(event: PlayerEvent): void {
    switch (event.kind) {
      case "playing":
        if (this.#restorePosition > 0) {
          const position = this.#restorePosition;
          this.#restorePosition = 0;
          this.seek(position);
        }
        if (this.#pauseWhenReady) {
          this.#pauseWhenReady = false;
          void api.pause();
        }
        this.#engineLoaded = true;
        this.status = "playing";
        this.#setPosition(event.positionMs);
        this.#syncNowPlaying();
        if (this.upcoming[0]) this.prefetch(this.upcoming[0]);
        this.extendRadio();
        break;
      case "paused":
        this.status = "paused";
        this.#setPosition(event.positionMs);
        this.#syncNowPlaying();
        break;
      case "progress":
        this.#setPosition(event.positionMs);
        break;
      case "ended":
        this.#engineLoaded = false;
        if (this.repeat === "one") void this.#load();
        else if (this.index + 1 < this.queue.length || this.repeat === "all") this.next();
        else {
          this.status = "paused";
          this.#syncNowPlaying();
        }
        break;
      case "stopped":
        this.#engineLoaded = false;
        this.status = "paused";
        this.#setPosition(0);
        this.#syncNowPlaying();
        break;
      case "error":
        this.status = "paused";
        this.#engineLoaded = false;
        this.#syncNowPlaying();
        toasts.error(format(i18n.t.errors.generic, { error: event.message }));
        break;
    }
  }

  #effectiveVolume(): number {
    return this.muted ? 0 : this.volume;
  }

  /**
   * The engine reports position four times a second. The progress bar glides between
   * reports with a compositor transition, so no JavaScript runs per frame.
   */
  #setPosition(positionMs: number): void {
    this.positionMs = this.durationMs > 0 ? Math.min(positionMs, this.durationMs) : positionMs;
  }
}

export const player = new Player();
