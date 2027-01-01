import { expect, test } from "vitest";
import { isTileKind, SYMBOLLED, TILE_KINDS } from "./pages";
import { readScene } from "./scene";
import { SAMPLE_WORDS, samplesOf } from "./tileSamples";
import { timelineReady } from "./timeline";

const at = new Date(2027, 0, 31, 23, 30);
const used = new Set<string>();
const samples = samplesOf(
  (key) => {
    used.add(key);
    return key;
  },
  at,
  "Europe/Lisbon",
);

test("every widget has an example, and every word is in one", () => {
  expect(Object.keys(samples.tiles).filter(isTileKind).sort()).toEqual([...TILE_KINDS].sort());
  // Those that the web and the phone draw by themselves say their own.
  const drawn = ["breathe", "reading", "siteText"];
  expect([...new Set([...used, ...drawn])].sort()).toEqual([...SAMPLE_WORDS]);
});

test("the examples are made of what the widgets read", () => {
  const { tiles, values, rows, summary, events, scene } = samples;
  const named = [
    ...tiles.values.config.values!,
    ...tiles.buttons.config.buttons!.flatMap((b) => b.value ?? []),
  ];
  for (const name of named) expect(values.map((v) => v.name)).toContain(name);
  expect(summary.groups.reduce((n, g) => n + g.count, 0)).toBe(rows.total);
  expect(timelineReady(tiles.timeline.config)).toBe(true);
  expect(events.occurrences.every((e) => e.start < e.end)).toBe(true);
  expect(readScene(JSON.stringify(scene))?.bodies).toHaveLength(4);
  for (const kind of SYMBOLLED) expect(tiles[kind as "clock"].config.symbol).toBe("usual");
});
