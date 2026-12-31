import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

const seconds = (file: string, what: RegExp) => {
  const found = what.exec(readFileSync(new URL(`../../../../${file}`, import.meta.url), "utf8"))?.[1];
  return Number(found?.replaceAll("_", ""));
};

// A long dictation was cut after 30 s by the server of the page, while the voice service was still writing it down.
it("each one waits a little longer than the one it asks", () => {
  const voice = seconds(
    "crates/agent/src/voice_local.rs",
    /"v1\/transcribe", &asked, audio, Duration::from_secs\((\d+)\)/,
  );
  const api = seconds(
    "crates/api/src/routes/voice.rs",
    /ANSWERS_WITHIN: Duration = Duration::from_secs\((\d+)\)/,
  );
  const page = seconds("apps/web/next.config.ts", /API_WAIT_MS = ([\d_]+)/) / 1000;
  expect(voice).toBeGreaterThanOrEqual(300);
  expect(api).toBeGreaterThan(voice);
  expect(page).toBeGreaterThan(api);
});
