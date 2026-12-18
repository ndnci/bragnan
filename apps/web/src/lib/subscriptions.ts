/**
 * Subscriptions used for models (ADR-0070): what the web app reads when the browser comes back
 * from OpenAI or OpenRouter, and which saved ChatGPT account a sign-in continues with.
 */

export type SubscriptionProvider = "chatgpt" | "openrouter";

/** Where the API sends the browser back: `#models=<outcome>&provider=<chatgpt|openrouter>`. */
export type SubscriptionReturn = { outcome: string; provider: SubscriptionProvider };

export function readReturn(hash: string): SubscriptionReturn | null {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const outcome = params.get("models");
  if (!outcome || !/^[a-z_]{1,40}$/.test(outcome)) return null;
  return { outcome, provider: params.get("provider") === "openrouter" ? "openrouter" : "chatgpt" };
}

/** The outcomes said in the Models section's words; the others are those of every sign-in. */
const OWN_OUTCOMES = new Set(["connected", "plan_off", "account_mismatch", "loopback_only"]);

/**
 * The message key for an outcome: the section's own words for this provider, else the words of
 * every sign-in (`oauth.outcome.*`), else a general failure. `has` says whether a key exists.
 */
export function returnMessageKey({ outcome, provider }: SubscriptionReturn, has: (key: string) => boolean) {
  const own = `settings.models.subs.outcome.${provider}.${outcome}`;
  if (OWN_OUTCOMES.has(outcome) && has(own)) return own;
  const general = `oauth.outcome.${outcome}`;
  return has(general) ? general : "oauth.outcome.failed";
}

type Account = { id: string; email?: string | null; connected: boolean };

/**
 * The account already in use, if any, and the saved one a new sign-in continues with (the most
 * recent that no longer answers): reusing it keeps the client OpenAI issued for it.
 */
export function chatgptAccounts<A extends Account>(accounts: A[]): { connected?: A; saved?: A } {
  return { connected: accounts.find((a) => a.connected), saved: accounts.find((a) => !a.connected) };
}
