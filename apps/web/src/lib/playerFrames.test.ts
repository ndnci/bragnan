import { beforeEach, expect, it, vi } from "vitest";
import { forgetPlayers, playerFrames } from "./playerFrames";

const API = "http://api";
const says = (origins: unknown) => vi.fn(async () => Response.json({ origins }));

beforeEach(forgetPlayers);

it("keeps what the API says for a minute", async () => {
  const api = says(["https://player.vimeo.com"]);
  expect(await playerFrames(API, api, 1_000)).toEqual(["https://player.vimeo.com"]);
  expect(await playerFrames(API, api, 60_000)).toEqual(["https://player.vimeo.com"]);
  expect(api).toHaveBeenCalledTimes(1);
  expect(await playerFrames(API, says([]), 61_001)).toEqual([]);
});

it("lets nothing else into the policy of the page", async () => {
  const bad = [
    "*",
    "https://a.example; script-src *",
    "http://a.example",
    "https://a.example/x",
    1,
    "https://b.example",
  ];
  expect(await playerFrames(API, says(bad), 1)).toEqual(["https://b.example"]);
  forgetPlayers();
  expect(await playerFrames(API, says("https://a.example"), 1)).toEqual([]);
});

it("shows nothing more while the API does not answer, and does not ask at each page", async () => {
  const down = vi.fn(async () => {
    throw new Error("down");
  });
  expect(await playerFrames(API, down, 1)).toEqual([]);
  expect(await playerFrames(API, down, 2)).toEqual([]);
  expect(down).toHaveBeenCalledTimes(1);
  expect(await playerFrames(API, says(["https://a.example"]), 60_002)).toEqual(["https://a.example"]);
  expect(await playerFrames(API, down, 120_003)).toEqual(["https://a.example"]);
});
