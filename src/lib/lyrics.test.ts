import { describe, expect, it } from "vitest";
import { activeRow, lyricLines } from "./lyrics";

describe("lyricLines", () => {
  it("keeps synced lines, shared stamps and long gaps", () => {
    const { rows, synced } = lyricLines("[00:12.50] First\n[00:15.00][00:40.00] Shared\n[01:02.00]\n", null);
    expect(synced).toBe(true);
    expect(rows[0]).toMatchObject({ timeMs: 12_500, text: "First", gap: false });
    expect(rows.some((row) => row.timeMs === 15_000 && row.text === "Shared")).toBe(true);
    expect(rows.some((row) => row.timeMs === 40_000 && row.text === "Shared")).toBe(true);
    expect(rows.some((row) => row.text === "♪" && row.gap)).toBe(true);
    expect(rows.at(-1)).toMatchObject({ timeMs: 62_000, text: "♪", gap: true });
  });

  it("falls back to plain lines and an empty state", () => {
    expect(lyricLines(null, "One\n\nTwo").rows.map((row) => row.text)).toEqual(["One", "♪", "Two"]);
    expect(lyricLines(null, "One\n\nTwo").synced).toBe(false);
    expect(lyricLines(null, null).rows).toEqual([]);
  });

  it("highlights the line that the position has reached", () => {
    const { rows } = lyricLines("[00:01.00] A\n[00:05.00] B\n", null);
    expect(activeRow(rows, 0)).toBe(-1);
    expect(activeRow(rows, 1000)).toBe(0);
    expect(activeRow(rows, 4999)).toBe(0);
    expect(activeRow(rows, 5000)).toBe(1);
  });
});
