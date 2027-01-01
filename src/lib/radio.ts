import { trackKey, type Track } from "$lib/types";

/** How many upcoming tracks Auto mode tries to keep ahead of the playhead. */
export const RADIO_LOW = 3;
/** How many new tracks one lookup may append. */
export const RADIO_BATCH = 5;

/** Tracks from a similarity lookup that are not already in the queue. */
export function takeSimilar(queue: Track[], incoming: Track[] | null | undefined, limit = RADIO_BATCH): Track[] {
  const seen = new Set(queue.map(trackKey));
  const picked: Track[] = [];
  for (const track of incoming ?? []) {
    const key = trackKey(track);
    if (seen.has(key)) continue;
    seen.add(key);
    picked.push(track);
    if (picked.length >= limit) break;
  }
  return picked;
}
