import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * What changes comes by itself, over the stream of the cards (ADR-0189, AGENTS.md, Live): nothing asks the server
 * again and again whether something changed. An interval is one of these:
 *  - `LIVE_REREAD_MS`, beside a change the server tells of, in case a word was lost;
 *  - decided from what was read (`q.state.data`): it follows some work, and ends with it;
 *  - one of these, with why nothing can tell of it.
 */
const ASKED_AGAIN: Record<string, string> = {
  "web/src/lib/api.ts › useUnreadMail":
    "a mail server tells Bragnan nothing: every five minutes, while a page that shows it is open",
  "web/src/lib/api.ts › useWeather":
    "the weather tells nobody: every half hour, while a page that shows it is open",
  "web/src/lib/api.ts › useNews":
    "other sites tell nobody what they publish: every half hour, while a page that shows them is open",
  "web/src/lib/api.ts › useRunLimits": "the time a request has left goes by without anything changing",
  "web/src/lib/api.ts › useServerUse":
    "the processor and the memory now, while their screen or a page that shows them is open",
  "web/src/lib/api.ts › useServerWork": "what the server does now, while its screen is open",
  "web/src/lib/api.ts › useServerJobLog":
    "only while the installer works, with its lines on screen: it is another program, which tells the server nothing",
  "web/src/lib/api.ts › useHelpers": "only while the helpers of a request work",
  "web/src/lib/api.ts › useLateWork": "what is late becomes so with time alone",
  "web/src/lib/api.ts › useChats": "only while a code waits to be typed in the chat app",
  "web/src/lib/api.ts › useRunBrowser": "only while a request browses: its browser is in another service",
  "web/src/lib/api.ts › useRunSight":
    "only while a request looks at the person's screen, which is stored nowhere",
  "mobile/src/ui/run/RunNow.tsx › RunHeld":
    "only while a request is queued: its turn depends on those of others",
  "mobile/src/ui/pages/server.tsx › ServerTile":
    "the processor and the memory now, while the page that shows them is open",
  "mobile/src/ui/Helpers.tsx › Helpers": "only while the helpers of a request work",
};

/** Timers that ask the server nothing: clocks, sounds and drawings. */
const TIMERS: Record<string, string> = {
  "web/src/components/ServerState.tsx": "a server that is away cannot say that it is back",
  "web/src/components/wake/WakeSetup.tsx": "a countdown",
  "web/src/components/scene/SceneView.tsx": "a drawing that moves",
  "web/src/components/panels/DevicePairing.tsx": "a countdown",
  "web/src/components/panels/calendar/TimeGrid.tsx": "a clock",
  "web/src/components/panels/vault/ItemDetail.tsx": "a countdown",
  "web/src/components/universe/UniverseCanvas.tsx": "a drawing that settles",
  "web/src/components/composer/VoicePill.tsx": "a clock",
  "mobile/src/ui/pages/Tile.tsx": "a clock",
  "mobile/src/ui/pages/small.tsx": "a countdown",
  "web/src/lib/recorder.ts": "listens to the microphone",
  "web/src/lib/together.ts": "tells the others that one is still there, and asks nothing",
  "web/src/lib/robotCheckFrame.ts": "measures the check that another service draws, and asks nothing",
  "web/src/lib/sight.ts": "looks at the camera or the screen being shown",
  "mobile/src/ui/Blocked.tsx": "a clock",
  "mobile/src/ui/Guide.tsx": "looks for a place on the screen",
  "mobile/src/ui/answer/Scene.tsx": "a drawing that moves",
  "mobile/src/ui/composer/VoicePill.tsx": "a clock, and the sound of the voice",
  "mobile/src/ui/run/WorkLog.tsx": "a clock",
  "mobile/src/ui/wake/WakeSetup.tsx": "a countdown",
  "mobile/src/voice.ts": "listens to the microphone",
  "desktop/src/dictate.ts": "a clock",
  "extension/src/lib/hands.ts": "keeps the extension awake, and asks the server nothing",
};

/** The value of an option, up to the comma or the bracket that ends it. */
function valueAt(text: string, from: number): string {
  let depth = 0;
  for (let i = from; i < text.length; i++) {
    const c = text[i]!;
    if ("([{".includes(c)) depth++;
    else if (")]}".includes(c) && depth-- === 0) return text.slice(from, i).trim();
    else if (c === "," && depth === 0) return text.slice(from, i).trim();
  }
  return text.slice(from).trim();
}

/** Every interval of a file that is neither the slow one nor decided from what was read, by the hook it is in. */
function askedAgain(text: string): string[] {
  return [...text.matchAll(/\brefetchInterval\b(\s*:)?/g)].flatMap(({ 0: found, 1: colon, index }) => {
    // Given by its name alone (`{ refetchInterval }`): what it is cannot be read here.
    const value = colon ? valueAt(text, index + found.length) : "";
    if (value === "false" || value === "LIVE_REREAD_MS") return [];
    if (value.includes("=>") && /\bdata\b/.test(value)) return [];
    const before = [...text.slice(0, index).matchAll(/^(?:export )?(?:default )?function (\w+)/gm)];
    return [before.at(-1)?.[1] ?? "?"];
  });
}

const apps = join(__dirname, "../../..");
const files = ["web/src", "mobile/src", "mobile/app", "extension/src", "desktop/src"]
  .filter((dir) => existsSync(join(apps, dir)))
  .flatMap((dir) =>
    readdirSync(join(apps, dir), { recursive: true, encoding: "utf8" })
      .filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f))
      .map((f) => join(apps, dir, f)),
  );
const read = (file: string): [name: string, text: string] => [
  relative(apps, file).replaceAll("\\", "/"),
  readFileSync(file, "utf8"),
];

describe("nothing asks the server again and again whether something changed (AGENTS.md, Live)", () => {
  it("every interval ends with some work, is the slow one, or has its reason above", () => {
    const found = files.map(read).flatMap(([name, text]) => askedAgain(text).map((fn) => `${name} › ${fn}`));
    expect([...new Set(found)].sort()).toEqual(Object.keys(ASKED_AGAIN).sort());
  });

  it("every other timer has its reason too", () => {
    const found = files
      .map(read)
      .filter(([, text]) => /\bsetInterval\(/.test(text))
      .map(([name]) => name);
    expect(found.sort()).toEqual(Object.keys(TIMERS).sort());
  });

  it("sees an interval however it is written", () => {
    const hook = (value: string) =>
      `export function useThings() {\n  return useQuery({ ${value}, enabled });\n}`;
    for (const value of [
      "refetchInterval: 5000",
      "refetchInterval: on ? 5_000 : false",
      "refetchInterval: EVERY",
      "refetchInterval: () => 5000",
      "refetchInterval",
    ])
      expect(askedAgain(hook(value)), value).toEqual(["useThings"]);
    for (const value of [
      "refetchInterval: LIVE_REREAD_MS",
      "refetchInterval: (q) => (q.state.data?.busy ? 2000 : false)",
      "refetchInterval: false",
    ])
      expect(askedAgain(hook(value)), value).toEqual([]);
  });
});
