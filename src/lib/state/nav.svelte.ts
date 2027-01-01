import { trackKey, type Provider, type Track } from "$lib/types";

export type Route =
  | { name: "home" }
  | { name: "search" }
  | { name: "liked" }
  | { name: "collection"; id: string }
  | { name: "artist"; provider: Provider; id: string }
  | { name: "release"; provider: Provider; id: string }
  | { name: "track-playlists"; track: Track }
  | { name: "settings" };

function sameRoute(a: Route, b: Route): boolean {
  if (a.name !== b.name) return false;
  if (a.name === "collection" && b.name === "collection") return a.id === b.id;
  if (a.name === "artist" && b.name === "artist") return a.provider === b.provider && a.id === b.id;
  if (a.name === "release" && b.name === "release") return a.provider === b.provider && a.id === b.id;
  if (a.name === "track-playlists" && b.name === "track-playlists") return trackKey(a.track) === trackKey(b.track);
  return true;
}

/** Browser-like history so the back and forward buttons behave the way users expect. */
class Navigation {
  #stack = $state<Route[]>([{ name: "home" }]);
  #index = $state(0);

  current = $derived(this.#stack[this.#index]);
  canBack = $derived(this.#index > 0);
  canForward = $derived(this.#index < this.#stack.length - 1);

  go(route: Route): void {
    if (sameRoute(route, this.current)) return;
    this.#stack = [...this.#stack.slice(0, this.#index + 1), route];
    this.#index = this.#stack.length - 1;
  }

  back(): void {
    if (this.canBack) this.#index -= 1;
  }

  forward(): void {
    if (this.canForward) this.#index += 1;
  }

  /** Drops routes that point to something deleted, e.g. a removed playlist. */
  forget(predicate: (route: Route) => boolean): void {
    const current = this.current;
    const kept = this.#stack.filter((r) => !predicate(r));
    this.#stack = kept.length > 0 ? kept : [{ name: "home" }];
    const index = this.#stack.indexOf(current);
    this.#index = index >= 0 ? index : this.#stack.length - 1;
  }
}

export const nav = new Navigation();
