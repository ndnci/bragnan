import { expect, test } from "vitest";
import { feedAddress, storiesOf } from "./news";

const item = (
  title: string,
  at: string | null = null,
  url: string | null = `https://a.example/${title}`,
) => ({
  title,
  url,
  about: null,
  at,
});

test("the last of all the sites comes first, and what has no date after them, in the order of its site", () => {
  const stories = storiesOf([
    { name: "A", items: [item("old", "2026-12-30T08:00:00Z"), item("older", "2026-12-29T08:00:00Z")] },
    { name: "B", items: [item("first"), item("second")] },
    { name: "C", items: [item("new", "2026-12-31T08:00:00Z")] },
  ]);
  expect(stories.map((s) => `${s.site} ${s.title}`)).toEqual([
    "C new",
    "A old",
    "A older",
    "B first",
    "B second",
  ]);
});

test("what two sites give is there once, and one site never hides the others", () => {
  const many = Array.from({ length: 40 }, (_, i) => item(`n${i}`, "2026-12-31T08:00:00Z"));
  const stories = storiesOf([
    { name: "A", items: many },
    { name: "B", items: [item("n0", "2026-12-31T08:00:00Z"), item("own", "2026-01-01T08:00:00Z")] },
  ]);
  expect(stories).toHaveLength(21);
  expect(stories.at(-1)!.title).toBe("own");
  expect(storiesOf([{ name: "A", items: many }])).toHaveLength(40);
});

test("the address of a site is read as people write it, over a secure connection", () => {
  expect(feedAddress("example.com/blog")).toBe("https://example.com/blog");
  expect(feedAddress("http://example.com/rss")).toBe("https://example.com/rss");
  expect(feedAddress("feed://example.com/rss")).toBe("https://example.com/rss");
  expect(feedAddress("feed:https://example.com/rss")).toBe("https://example.com/rss");
  for (const no of ["", "localhost", "a b.com", "ftp://example.com", `example.com/${"a".repeat(500)}`])
    expect(feedAddress(no)).toBeNull();
});
