/** Sends the days of this phone to the person's own instance (ADR-0217): sums and averages, never each measure. */
import { unwrap, type BragnanClient } from "@bragnan/sdk";
import { choose, type Choices } from "@/phone";
import { phoneHealth } from "./phone";

const DAY = 86_400_000;
/** The first time; an Android phone gives no more than 30 days before it was asked. */
const FIRST_DAYS = 30;
/** Then: a watch that was not near the phone tells its days later. */
const AGAIN_DAYS = 7;

/** Reads and sends. Returns how many days there were something to say of. */
export async function sendHealth(api: BragnanClient, instance: string, choices: Choices) {
  if (!phoneHealth) return 0;
  const now = new Date();
  const before = choices.healthSent[instance] ? AGAIN_DAYS : FIRST_DAYS;
  const from = new Date(now.getFullYear(), now.getMonth(), now.getDate() - before + 1);
  const days = await phoneHealth.read(from, now);
  if (days.length === 0) return 0;
  await unwrap(api.PUT("/api/v1/health-data/days", { body: { source: phoneHealth.source, days } }));
  await choose({ healthSent: { ...choices.healthSent, [instance]: new Date(now.getTime()).toISOString() } });
  return days.length;
}

/** Whether what was sent last is old enough to send again by itself. */
export const isDue = (sent: string | undefined, tried: number) =>
  Date.now() - Math.max(tried, sent ? Date.parse(sent) : 0) > DAY / 24;
