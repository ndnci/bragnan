// Tests of announce-discord.mjs against a Discord of our own. Run by ci.yml:
//   node --test .github/scripts/announce-discord.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { test } from "node:test";
import {
  announce,
  chunks,
  EMBED_CHARS,
  MAX_MESSAGES,
  messagesOf,
  pictureOf,
  sectionOf,
  toDiscord,
  wayOf,
  withoutPictures,
} from "./announce-discord.mjs";

const CHANGELOG = `# Changelog

## Unreleased

Nothing yet.

## 0.2.0 — 2026-12-25

### Tables
- **Tables arrive.** A first sentence that the changelog
  cuts in two.
- Second, for @everyone.

## 0.1.0 — 2026-12-01

- The first one.
`;
const CHANNEL = "123456789012345678";
const BOT = { DISCORD_BOT_TOKEN: "the-token", DISCORD_RELEASES_CHANNEL_ID: CHANNEL };
const WEBHOOK = "https://discord.com/api/webhooks/123456789012345678/the-secret_part";

/** A Discord that answers what `answer` says; null for the ordinary answer. */
async function discord(answer = () => null, type = 0) {
  const calls = [];
  const kept = [];
  const server = createServer(async (req, res) => {
    let text = "";
    for await (const part of req) text += part;
    const body = text ? JSON.parse(text) : null;
    const asked = { method: req.method, path: req.url, auth: req.headers.authorization, body };
    calls.push(asked);
    let [status, json] = answer(asked, calls.length) ?? [200, null];
    if (!json) {
      if (req.method === "POST" && /(messages|wait=true)$/.test(req.url)) {
        json = { id: String(kept.length + 1), ...body };
        kept.push(json);
      } else if (req.url.includes("/messages?")) json = kept;
      else json = { type };
    }
    res.writeHead(status, { "Content-Type": "application/json" }).end(JSON.stringify(json));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const api = `http://127.0.0.1:${server.address().port}`;
  const lines = [];
  const waits = [];
  const run = (env, more = {}) =>
    announce({
      tag: "v0.2.0",
      changelog: CHANGELOG,
      env,
      api,
      // The webhook's own address is discord.com: it is sent here instead.
      fetch: (url, init) => fetch(url.replace("https://discord.com/api", api), init),
      sleep: async (ms) => void waits.push(ms),
      log: (line) => lines.push(line),
      ...more,
    });
  return { run, calls, kept, lines, waits, said: () => lines.join("\n"), stop: () => server.close() };
}
const withDiscord = (name, body, ...args) =>
  test(name, async () => {
    const d = await discord(...args);
    try {
      await body(d);
      assert.doesNotMatch(d.said(), /the-token|the-secret_part/, "a secret was printed");
    } finally {
      d.stop();
    }
  });

test("the section of a version, and only it", () => {
  assert.match(sectionOf(CHANGELOG, "0.2.0"), /^### Tables[\s\S]*@everyone\.$/);
  assert.equal(sectionOf(CHANGELOG, "0.1.0"), "- The first one.");
  assert.equal(sectionOf(CHANGELOG, "0.1"), "");
});

test("lines cut for their width are joined, nested lists stay", () => {
  assert.equal(
    toDiscord("### A\n- One\n  two\n  - Inner\n    end\n\nText\nmore"),
    "### A\n- One two\n  - Inner end\n\nText more",
  );
});

test("a long text is cut between lines, a heading with what follows it", () => {
  const parts = chunks(`${"- line of text\n".repeat(20)}### Next\n${"- other\n".repeat(20)}`, 310);
  assert.ok(parts.length > 1 && parts.every((p) => p.length <= 310));
  assert.ok(
    parts.every((p) => !/### Next$/.test(p)),
    "a heading is alone at the end of a part",
  );
  assert.ok(chunks("x".repeat(1000), 100).every((p) => p.length <= 100));
});

test("every version of the real changelog fits in what Discord accepts", () => {
  const changelog = readFileSync(new URL("../../CHANGELOG.md", import.meta.url), "utf8");
  const versions = [...changelog.matchAll(/^## (\d+\.\d+\.\d+)/gm)].map((m) => m[1]);
  assert.ok(versions.length > 5);
  for (const version of versions) {
    const messages = messagesOf({
      version,
      section: sectionOf(changelog, version),
      repository: "ndnci/bragnan",
    });
    assert.ok(messages.length >= 1 && messages.length <= MAX_MESSAGES, version);
    for (const m of messages) assert.ok(m.embeds[0].description.length <= EMBED_CHARS, version);
  }
});

test("a changelog too long ends with a link to the rest", () => {
  const messages = messagesOf({
    version: "0.2.0",
    section: "- a line of the list\n".repeat(3000),
    repository: "ndnci/bragnan",
  });
  assert.equal(messages.length, MAX_MESSAGES);
  const last = messages.at(-1).embeds[0].description;
  assert.ok(last.length <= EMBED_CHARS);
  assert.match(last, /\[Read the rest\]\(https:\/\/github\.com\/ndnci\/bragnan\/releases\/tag\/v0\.2\.0\)$/);
});

test("who writes: the bot, else the webhook, else nobody", () => {
  assert.equal(wayOf({ ...BOT, DISCORD_RELEASES_WEBHOOK_URL: WEBHOOK }).way.bot, "the-token");
  const half = wayOf({ DISCORD_BOT_TOKEN: "the-token", DISCORD_RELEASES_WEBHOOK_URL: WEBHOOK });
  assert.equal(half.way.webhook, WEBHOOK);
  assert.match(half.warnings[0], /CHANNEL_ID is missing/);
  assert.equal(wayOf({ DISCORD_BOT_TOKEN: "", DISCORD_RELEASES_CHANNEL_ID: "" }).way, null);
  for (const url of [
    "https://example.org/api/webhooks/1/a",
    "http://discord.com/api/webhooks/1/a",
    "https://discord.com.example.org/api/webhooks/1/a",
  ]) {
    assert.equal(wayOf({ DISCORD_RELEASES_WEBHOOK_URL: url }).way, null, url);
  }
});

withDiscord("without a secret nothing is called and nothing is wrong", async (d) => {
  await d.run({});
  assert.equal(d.calls.length, 0);
  assert.doesNotMatch(d.said(), /::warning/);
});

withDiscord("the bot writes once, and nobody is notified by the text", async (d) => {
  await d.run(BOT);
  await d.run(BOT);
  assert.equal(d.kept.length, 1);
  assert.equal(d.kept[0].embeds[0].title, "Bragnan 0.2.0");
  assert.deepEqual(d.kept[0].allowed_mentions, { parse: [] });
  assert.ok(d.calls.every((c) => c.auth === "Bot the-token"));
  assert.ok(!d.calls.some((c) => c.path.endsWith("/crosspost")));
  assert.match(d.said(), /already in the channel/);
});

withDiscord(
  "an announcement channel passes it on",
  async (d) => {
    await d.run(BOT);
    assert.equal(d.calls.at(-1).path, `/channels/${CHANNEL}/messages/1/crosspost`);
  },
  () => null,
  5,
);

withDiscord("the webhook writes without the bot", async (d) => {
  await d.run({ DISCORD_RELEASES_WEBHOOK_URL: WEBHOOK });
  assert.equal(d.kept.length, 1);
  assert.equal(d.calls[0].auth, undefined);
});

withDiscord(
  "a limit is waited for, as long as Discord says",
  async (d) => {
    await d.run({ DISCORD_RELEASES_WEBHOOK_URL: WEBHOOK });
    assert.deepEqual(d.waits, [1500]);
    assert.equal(d.kept.length, 1);
  },
  (_, n) => (n === 1 ? [429, { retry_after: 1.5 }] : null),
);

withDiscord(
  "a Discord that always fails is asked three times, then it is a warning",
  async (d) => {
    await d.run({ DISCORD_RELEASES_WEBHOOK_URL: WEBHOOK });
    assert.equal(d.calls.length, 3);
    assert.match(d.said(), /::warning.*not announced/);
  },
  () => [500, { message: "down" }],
);

withDiscord(
  "a refusal is not tried again",
  async (d) => {
    await d.run(BOT);
    assert.equal(d.calls.filter((c) => c.method === "POST").length, 1);
    assert.match(d.said(), /::warning.*Missing Access/);
  },
  () => [403, { message: "Missing Access" }],
);

withDiscord("a dry run, a pre-release and an unknown version send nothing", async (d) => {
  await d.run(BOT, { dryRun: true });
  assert.match(d.said(), /1 message\(s\), by the bot/);
  await d.run(BOT, { tag: "v0.3.0-rc.1" });
  await d.run(BOT, { tag: "v9.9.9" });
  assert.equal(d.calls.length, 0);
});

withDiscord("without a tag, the newest version of the changelog", async (d) => {
  await d.run(BOT, { tag: "" });
  assert.equal(d.kept[0].embeds[0].title, "Bragnan 0.2.0");
});

const address = (n) => `https://github.com/user-attachments/assets/0000000${n}-0000-4000-8000-000000000000`;
const picture = (light, dark) =>
  `<picture><source media="(prefers-color-scheme: dark)" srcset="${address(dark)}"><img src="${address(light)}" alt="A menu" width="340"></picture>`;
const SHOWN = [
  "### Menus",
  "- **Shorter.**",
  "",
  "  | Before | After |",
  "  | --- | --- |",
  `  | ${picture(1, 2)} | ${picture(3, 4)} |`,
  "",
  "- Second.",
  "",
  `  ${picture(5, 6)}`,
  "",
  "- Third.",
].join("\n");

test("the first picture goes with the first message, and none is left in the text", () => {
  assert.equal(pictureOf(SHOWN), address(4), "what is after the change, dark");
  assert.equal(
    toDiscord(withoutPictures(SHOWN)).replaceAll("\n\n", "\n"),
    "### Menus\n- **Shorter.**\n- Second.\n- Third.",
  );
  const [first] = messagesOf({ version: "0.2.0", section: SHOWN, repository: "a/b" });
  assert.deepEqual(first.embeds[0].image, { url: address(4) });
  assert.ok(!first.embeds[0].description.includes("<picture>"));
  const [plain] = messagesOf({ version: "0.2.0", section: "- One.", repository: "a/b" });
  assert.ok(!("image" in plain.embeds[0]));
});
