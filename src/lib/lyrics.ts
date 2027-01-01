export interface LyricRow {
  timeMs: number;
  text: string;
  gap: boolean;
}

export interface LyricLines {
  rows: LyricRow[];
  synced: boolean;
}

/** LRCLIB returns one LRC document, or plain text when no sync exists. */
export function lyricLines(synced: string | null, plain: string | null): LyricLines {
  if (synced) {
    const parsed = parseLrc(synced);
    const rows: LyricRow[] = [];
    for (let i = 0; i < parsed.length; i++) {
      const line = parsed[i];
      const next = parsed[i + 1];
      if (!line.text) {
        rows.push({ timeMs: line.timeMs, text: "♪", gap: true });
        continue;
      }
      rows.push({ timeMs: line.timeMs, text: line.text, gap: false });
      if (next && next.text && next.timeMs - line.timeMs > 12_000) {
        rows.push({ timeMs: line.timeMs + 1, text: "♪", gap: true });
      }
    }
    return { rows, synced: rows.length > 0 };
  }
  if (plain && plain.trim()) {
    const rows = plain.split(/\r?\n/).map((text) => {
      const trimmed = text.trim();
      return { timeMs: -1, text: trimmed || "♪", gap: trimmed.length === 0 };
    });
    return { rows, synced: false };
  }
  return { rows: [], synced: false };
}

export function activeRow(rows: LyricRow[], positionMs: number): number {
  let active = -1;
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].timeMs >= 0 && rows[i].timeMs <= positionMs) active = i;
  }
  return active;
}

function parseLrc(synced: string): { timeMs: number; text: string }[] {
  const lines: { timeMs: number; text: string }[] = [];
  for (const raw of synced.split(/\r?\n/)) {
    const stamps = [...raw.matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)];
    if (stamps.length === 0) continue;
    const text = raw.replace(/\[[^\]]*\]/g, "").trim();
    for (const stamp of stamps) {
      const minutes = Number(stamp[1]);
      const seconds = Number(stamp[2]);
      if (!Number.isFinite(minutes) || !Number.isFinite(seconds)) continue;
      lines.push({ timeMs: Math.round(minutes * 60_000 + seconds * 1000), text });
    }
  }
  lines.sort((a, b) => a.timeMs - b.timeMs);
  return lines;
}
