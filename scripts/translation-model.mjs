// The model that translates the interface (translate.mjs) and the README (translate-readme.mjs), on Vercel AI
// Gateway: one place for its address, its name, its key and what to do when the quota is used up.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
export const BASE_URL = "https://ai-gateway.vercel.sh/v1";
export const MODEL = "deepseek/deepseek-v4.1-flash";
export const KEY = "AI_GATEWAY_TRANSLATION_API_KEY";
export const NO_KEY = `Set ${KEY} (a key of Vercel AI Gateway) in the environment or in .env.`;

/** The longest wait for a quota that renews, as long as translify's own: six hours. */
const LONGEST_WAIT = 21_600;
/** How many times one question waits for the quota before it gives up. */
const WAITS = 3;

/** The key, from the environment or from .env. */
export function translationKey() {
  if (process.env[KEY]) return process.env[KEY];
  const dotenv = join(ROOT, ".env");
  if (!existsSync(dotenv)) return undefined;
  const line = readFileSync(dotenv, "utf8").match(new RegExp(`^${KEY}=(.*)$`, "m"));
  return line?.[1].trim().replace(/^["']|["']$/g, "") || undefined;
}

/** One request to the model: its whole answer. It waits when the service says when the quota renews. */
export async function complete(key, body) {
  for (let waits = 0; ; waits++) {
    const res = await fetch(`${BASE_URL}/chat/completions`, {
      method: "POST",
      // A connection that says nothing any more must not hold the other languages up.
      signal: AbortSignal.timeout(480_000),
      headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
      body: JSON.stringify({ model: MODEL, temperature: 0, ...body }),
    });
    if (res.ok) return res.json();
    const seconds = Number(res.headers.get("retry-after"));
    if (res.status !== 429 || !(seconds > 0) || seconds > LONGEST_WAIT || waits === WAITS)
      throw new Error(`the model answered ${res.status}`);
    console.warn(`The quota is used up: waiting ${Math.ceil(seconds / 60)} min, until it renews.`);
    await new Promise((done) => setTimeout(done, seconds * 1000));
  }
}
