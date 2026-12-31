// Posts what is new in a version of Bragnan, its section of CHANGELOG.md, to a Discord channel. The last
// job of images.yml calls it (announce.yml), once everything of the version can be downloaded.
//
//   node .github/scripts/announce-discord.mjs v0.14.0             posts it
//   node .github/scripts/announce-discord.mjs v0.14.0 --dry-run   prints the messages, sends nothing
//
// With DISCORD_BOT_TOKEN and DISCORD_RELEASES_CHANNEL_ID the bot writes, and an announcement channel also
// passes the messages on to the servers that follow it. Otherwise the webhook of the channel writes, with
// DISCORD_RELEASES_WEBHOOK_URL. With neither, nothing happens.
//
// It never fails a release: whatever goes wrong is a warning, and the exit status is 0.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export const API = "https://discord.com/api/v10";
/** Discord accepts 4,096 characters in the description of an embed (developers/resources/message). */
export const EMBED_CHARS = 4096;
/** A longer changelog ends with a link to the rest. */
export const MAX_MESSAGES = 6;
const COLOR = 0x8b7cf6;
const TRIES = 3;
const MAX_WAIT_S = 60;
const REST = "…";

/** The section of a version, without its heading; "" when the changelog has none. */
export function sectionOf(changelog, version) {
  const lines = changelog.split(/\r?\n/);
  const start = lines.findIndex((l) => l === `## ${version}` || l.startsWith(`## ${version} `));
  if (start < 0) return "";
  const end = lines.findIndex((l, i) => i > start && l.startsWith("## "));
  return lines
    .slice(start + 1, end < 0 ? undefined : end)
    .join("\n")
    .trim();
}

/** The pictures of the notes (ADR-0279), as release-pictures.py writes them: one to a line, or a Before / After table. */
const PICTURE =
  /<picture><source media="\(prefers-color-scheme: dark\)" srcset="(https:\/\/github\.com\/user-attachments\/assets\/[0-9a-f-]{36})"><img [^<>]*><\/picture>/g;

/** The first picture of a section, dark like most of Discord; what is after when it shows a change. */
export function pictureOf(section) {
  const line = section.split("\n").find((l) => l.match(PICTURE));
  return line ? [...line.matchAll(PICTURE)].at(-1)[1] : null;
}

/** A section without its pictures, nor the tables that only hold them. */
export function withoutPictures(section) {
  const kept = [];
  for (const line of section.split("\n")) {
    if (!line.match(PICTURE)) {
      kept.push(line);
      continue;
    }
    while (/^\s*(\||$)/.test(kept.at(-1) ?? "end")) kept.pop();
  }
  return kept.join("\n").trim();
}

/** Discord shows every line break of a text: the lines the changelog only cut for their width are joined. */
export function toDiscord(section) {
  const out = [];
  for (const line of section.split("\n")) {
    const text = line.trim();
    const starts = text === "" || /^(#{1,6} |[-*] |\d+\. |> )/.test(text);
    const before = out.at(-1);
    if (starts || before === undefined || before === "" || /^#{1,6} /.test(before)) {
      out.push(starts ? line.trimEnd() : text);
    } else {
      out[out.length - 1] = `${before} ${text}`;
    }
  }
  return out
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** Cuts a text between its lines, a heading always with what follows it. */
export function chunks(text, size) {
  const out = [];
  let current = "";
  const push = () => {
    if (current.trim()) out.push(current.trim());
    current = "";
  };
  for (const whole of text.split("\n")) {
    for (const line of cutLine(whole, size)) {
      if (current.length + line.length + 1 > size) {
        // A heading left alone at the bottom goes with the next part.
        const alone = current.match(/(?:^|\n)(#{1,6} [^\n]*)\n*$/);
        const heading = alone && alone[1].length + line.length + 2 <= size ? alone[1] : "";
        if (heading) current = current.slice(0, alone.index);
        push();
        current = heading ? `${heading}\n` : "";
      }
      current += `${line}\n`;
    }
  }
  push();
  return out;
}

function cutLine(line, size) {
  const parts = [];
  let rest = line;
  while (rest.length > size - 1) {
    const space = rest.lastIndexOf(" ", size - 1);
    const at = space > 0 ? space : size - 1;
    parts.push(rest.slice(0, at));
    rest = rest.slice(at).trimStart();
  }
  return [...parts, rest];
}

export const titleOf = (version) => `Bragnan ${version}`;

/** The messages of a version, as Discord takes them. */
export function messagesOf({ version, section, repository }) {
  const url = `https://github.com/${repository}/releases/tag/v${version}`;
  let parts = chunks(toDiscord(withoutPictures(section)), EMBED_CHARS);
  if (parts.length > MAX_MESSAGES) {
    const more = `\n${REST} [Read the rest](${url})`;
    parts = parts.slice(0, MAX_MESSAGES);
    parts[MAX_MESSAGES - 1] = chunks(parts[MAX_MESSAGES - 1], EMBED_CHARS - more.length)[0] + more;
  }
  const picture = pictureOf(section);
  return parts.map((description, i) => ({
    // Nothing in the text can notify anybody.
    allowed_mentions: { parse: [] },
    embeds: [
      {
        ...(i === 0 ? { title: titleOf(version), url } : {}),
        ...(i === 0 && picture ? { image: { url: picture } } : {}),
        description,
        color: COLOR,
      },
    ],
  }));
}

/** Where to write: the bot, else the webhook, else nowhere, with the reason in words. */
export function wayOf(env) {
  const token = env.DISCORD_BOT_TOKEN?.trim();
  const channel = env.DISCORD_RELEASES_CHANNEL_ID?.trim();
  const webhook = env.DISCORD_RELEASES_WEBHOOK_URL?.trim();
  const warnings = [];
  if (token && channel) {
    if (/^\d{15,25}$/.test(channel)) return { way: { bot: token, channel }, warnings };
    warnings.push("DISCORD_RELEASES_CHANNEL_ID is not the identifier of a channel (only digits)");
  } else if (token || channel) {
    warnings.push(
      `${token ? "DISCORD_RELEASES_CHANNEL_ID" : "DISCORD_BOT_TOKEN"} is missing: the bot cannot write`,
    );
  }
  if (webhook) {
    if (
      /^https:\/\/(?:(?:canary|ptb)\.)?discord(?:app)?\.com\/api\/(?:v\d+\/)?webhooks\/\d+\/[\w-]+$/.test(
        webhook,
      )
    ) {
      return { way: { webhook }, warnings };
    }
    warnings.push("DISCORD_RELEASES_WEBHOOK_URL is not the address of a Discord webhook");
  }
  return { way: null, warnings };
}

/** One call. A limit or a failure of Discord is tried again, three times in all, then it is an error. */
async function call(url, { method = "GET", token, body, fetch, sleep }) {
  for (let attempt = 1; ; attempt += 1) {
    let status = 0;
    let wait = attempt * 2;
    let said = "no answer";
    try {
      const answer = await fetch(url, {
        method,
        headers: {
          "User-Agent": "DiscordBot (https://github.com/ndnci/bragnan, 1)",
          ...(token ? { Authorization: `Bot ${token}` } : {}),
          ...(body ? { "Content-Type": "application/json" } : {}),
        },
        body: body && JSON.stringify(body),
        signal: AbortSignal.timeout(20_000),
      });
      const json = await answer.json().catch(() => null);
      if (answer.ok) return json;
      status = answer.status;
      said = `${status}${json?.message ? ` ${json.message}` : ""}`;
      if (status === 429) wait = Number(json?.retry_after ?? answer.headers.get("retry-after")) || wait;
    } catch {
      // The message of the error may hold the address, and the address of a webhook is a secret.
    }
    const passing = status === 0 || status === 429 || status >= 500;
    if (!passing || attempt >= TRIES || wait > MAX_WAIT_S) throw new Error(`Discord answered: ${said}`);
    await sleep(wait * 1000);
  }
}

/** Posts the messages. Returns what happened, in words. */
export async function post({
  way,
  version,
  messages,
  api = API,
  fetch = globalThis.fetch,
  sleep = pause,
  warn,
}) {
  const tools = { fetch, sleep };
  if (way.webhook) {
    for (const body of messages) await call(`${way.webhook}?wait=true`, { method: "POST", body, ...tools });
    return `posted by the webhook (${messages.length})`;
  }
  const channel = `${api}/channels/${way.channel}`;
  const token = way.bot;
  // The job may be run again. Without the right to read the channel, it writes all the same.
  const recent = await call(`${channel}/messages?limit=100`, { token, ...tools }).catch(() => []);
  if ((recent ?? []).some((m) => m.embeds?.some((e) => e.title === titleOf(version)))) {
    return "already in the channel: nothing posted (delete it there to post it again)";
  }
  const posted = [];
  for (const body of messages) {
    posted.push(await call(`${channel}/messages`, { method: "POST", token, body, ...tools }));
  }
  try {
    const { type } = await call(channel, { token, ...tools });
    if (type !== 5) return `posted by the bot (${posted.length})`;
    for (const { id } of posted) {
      await call(`${channel}/messages/${id}/crosspost`, { method: "POST", token, ...tools });
    }
    return `posted by the bot, and passed on to the servers that follow the channel (${posted.length})`;
  } catch (error) {
    warn(`it is in the channel, but was not passed on to the servers that follow it. ${error.message}`);
    return `posted by the bot (${posted.length})`;
  }
}

const pause = (ms) => new Promise((done) => setTimeout(done, ms));

/** Everything, from a tag to the channel. Never throws. */
export async function announce({ tag, changelog, env, dryRun = false, log = console.log, ...options }) {
  const warn = (text) =>
    log(`::warning title=Discord::${text.replaceAll("%", "%25").replace(/\r?\n/g, " ")}`);
  try {
    const version = (tag || changelog.match(/^## (\d+\.\d+\.\d+\S*)/m)?.[1] || "").replace(/^v/, "");
    if (!/^\d+\.\d+\.\d+$/.test(version)) return log(`nothing to announce for "${version}"`);
    const section = sectionOf(changelog, version);
    if (!section) return warn(`CHANGELOG.md has nothing about ${version}: nothing posted`);
    const repository = env.GITHUB_REPOSITORY || "ndnci/bragnan";
    const messages = messagesOf({ version, section, repository });
    const { way, warnings } = wayOf(env);
    warnings.forEach(warn);
    if (dryRun) {
      const how = way ? (way.webhook ? "the webhook" : "the bot") : "nobody, no secret is set";
      log(`${version}: ${messages.length} message(s), by ${how}. Nothing is sent.`);
      return messages.forEach((m) => log(`\n--- ${m.embeds[0].title ?? "next"}\n${m.embeds[0].description}`));
    }
    if (!way) return log("no Discord secret is set: nothing posted");
    log(`${version}: ${await post({ way, version, messages, warn, ...options })}`);
  } catch (error) {
    warn(`the version was not announced, or only in part. ${error.message}`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  let changelog = "";
  try {
    changelog = readFileSync(new URL("../../CHANGELOG.md", import.meta.url), "utf8");
  } catch {
    // Said below: there is nothing about the version.
  }
  await announce({
    tag: args.find((a) => !a.startsWith("--")),
    dryRun: args.includes("--dry-run"),
    changelog,
    env: process.env,
  });
}
