import { describe, expect, it } from "vitest";
import contract from "../../../contracts/media-players.json";
import { parseMarkdown } from "./markdown";
import { linkAlone, mayPlay, playerOf, waiting } from "./media";

const VIDEO = "M7lc1UVf-VE";
const YOUTUBE = `https://www.youtube-nocookie.com/embed/${VIDEO}?autoplay=1`;
const frame = (url: string, sites?: string[]) => playerOf(url, { sites })?.frame ?? null;

describe("the player of a link", () => {
  it("knows the addresses people copy from each platform", () => {
    for (const url of [
      `https://www.youtube.com/watch?v=${VIDEO}`,
      `https://www.youtube.com/watch?app=desktop&v=${VIDEO}&list=PL123`,
      `https://m.youtube.com/watch?v=${VIDEO}`,
      `https://youtu.be/${VIDEO}?si=abc`,
      `https://www.youtube.com/shorts/${VIDEO}`,
      `https://WWW.YouTube.com/live/${VIDEO}`,
    ])
      expect(frame(url), url).toBe(YOUTUBE);
    expect(frame("https://www.youtube.com/playlist?list=PLabcdefghijkl")).toBe(
      "https://www.youtube-nocookie.com/embed?listType=playlist&list=PLabcdefghijkl&autoplay=1",
    );
    expect(frame("https://vimeo.com/76979871")).toBe(
      "https://player.vimeo.com/video/76979871?dnt=1&autoplay=1",
    );
    expect(frame("https://www.dailymotion.com/video/xc8b38q")).toBe(
      "https://geo.dailymotion.com/player.html?video=xc8b38q",
    );
    expect(frame("https://dai.ly/xc8b38q")).toBe("https://geo.dailymotion.com/player.html?video=xc8b38q");
    expect(frame("https://soundcloud.com/forss/flickermood?utm=x")).toBe(
      "https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fforss%2Fflickermood&auto_play=true",
    );
    expect(playerOf("https://soundcloud.com/forss/sets/soulhack")?.height).toBe(352);
    expect(playerOf("https://open.spotify.com/intl-fr/track/0Lr4kGOYn9l83EjuK6cZFQ?si=1")).toEqual({
      platform: "spotify",
      name: "Spotify",
      kind: "sound",
      frame: "https://open.spotify.com/embed/track/0Lr4kGOYn9l83EjuK6cZFQ",
      origin: "https://open.spotify.com",
      height: 152,
    });
  });

  it("starts at the moment of the link", () => {
    expect(frame(`https://youtu.be/${VIDEO}?t=90`)).toBe(`${YOUTUBE}&start=90`);
    expect(frame(`https://www.youtube.com/watch?v=${VIDEO}&t=1h2m3s`)).toBe(`${YOUTUBE}&start=3723`);
    expect(frame(`https://youtu.be/${VIDEO}?t=now`)).toBe(YOUTUBE);
  });

  it("opens a PeerTube video only on the servers the instance named", () => {
    const url = "https://video.example/w/kkGMgK9ZtnKfYAgnEtQxbv";
    expect(frame(url)).toBeNull();
    expect(frame(url, ["other.example"])).toBeNull();
    expect(frame(url, ["video.example"])).toBe(
      "https://video.example/videos/embed/kkGMgK9ZtnKfYAgnEtQxbv?autoplay=1",
    );
    expect(frame("https://video.example/about", ["video.example"])).toBeNull();
    expect(mayPlay(url)).toBe(true);
    expect(mayPlay("https://video.example/about")).toBe(false);
  });

  it("leaves everything else a link", () => {
    for (const url of [
      "https://example.org/song.mp3",
      `https://youtube.com.example.org/watch?v=${VIDEO}`,
      `https://www.youtube.com@example.org/watch?v=${VIDEO}`,
      `https://example.org/?u=https://www.youtube.com/watch?v=${VIDEO}`,
      `javascript:https://www.youtube.com/watch?v=${VIDEO}`,
      "https://www.youtube.com/@bragnan",
      `https://www.youtube.com/watch?v=${VIDEO}abc`,
      "https://soundcloud.com/forss",
      "https://soundcloud.com/forss/tracks",
      "https://soundcloud.com/discover/sets",
      "https://open.spotify.com/user/ada",
      "https://vimeo.com/blog/post",
      "/files",
    ])
      expect(frame(url, ["youtube.com.example.org"]), url).toBeNull();
  });

  it("never leaves the address of the platform, and the phone has its own", () => {
    for (const p of contract.players) {
      expect(p.origin, p.id).toMatch(/^https:\/\/(\{site\}|[a-z0-9.-]+)$/);
      for (const r of p.rules) {
        expect(r.link.startsWith(p.sites ? "^/" : "^https?://"), `${p.id}: ${r.link}`).toBe(true);
        expect(r.frame.startsWith("/"), r.frame).toBe(true);
      }
    }
    expect(playerOf(`https://youtu.be/${VIDEO}`, { app: true })?.origin).toBe("https://www.youtube.com");
  });
});

describe("a link alone", () => {
  const alone = (text: string) => linkAlone(parseMarkdown(text)[0]!);
  it("is one with nothing beside it", () => {
    expect(alone("https://youtu.be/x")).toEqual({ url: "https://youtu.be/x" });
    expect(alone("[The **talk**](https://youtu.be/x)")).toEqual({
      url: "https://youtu.be/x",
      title: "The talk",
    });
    expect(alone("See https://youtu.be/x")).toBeNull();
    expect(alone("https://youtu.be/x https://youtu.be/y")).toBeNull();
    expect(alone("# https://youtu.be/x")).toBeNull();
  });
});

it("a player that is there from the start waits for somebody to press", () => {
  for (const [url, still] of [
    [`https://youtu.be/${VIDEO}`, `https://www.youtube-nocookie.com/embed/${VIDEO}?`],
    [`https://youtu.be/${VIDEO}?t=90`, `https://www.youtube-nocookie.com/embed/${VIDEO}?&start=90`],
    ["https://vimeo.com/123456789", "https://player.vimeo.com/video/123456789?dnt=1"],
  ] as const)
    expect(waiting(playerOf(url)!).frame).toBe(still);
  const sound = waiting(playerOf("https://soundcloud.com/ada/a-song")!).frame;
  expect(sound).toMatch(/^https:\/\/w\.soundcloud\.com\/player\/\?url=/);
  expect(sound).not.toContain("auto_play");
});
