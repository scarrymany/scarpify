import { describe, expect, it } from "vitest";
import { takeSimilar } from "./radio";
import type { Track } from "./types";

function track(id: string, provider: Track["provider"] = "youtube"): Track {
  return { id, provider, title: id, artists: ["A"], album: null, durationMs: 1000, artwork: null, url: null };
}

describe("takeSimilar", () => {
  it("skips tracks already queued and caps the batch", () => {
    const queue = [track("1"), track("2", "soundcloud")];
    const incoming = [track("1"), track("2", "soundcloud"), track("3"), track("3"), track("4"), track("5"), track("6")];
    expect(takeSimilar(queue, incoming, 3).map((item) => item.id)).toEqual(["3", "4", "5"]);
  });

  it("treats the same id on another provider as a different track", () => {
    expect(takeSimilar([track("1", "youtube")], [track("1", "soundcloud")]).map((item) => item.provider)).toEqual(["soundcloud"]);
  });

  it("accepts an empty lookup", () => {
    expect(takeSimilar([track("1")], undefined)).toEqual([]);
  });
});
