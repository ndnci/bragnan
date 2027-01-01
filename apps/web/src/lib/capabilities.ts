/** What roles allow, one by one (ADR-0096): the closed list of `bragnan_core::access`. */
export const CAPABILITIES = [
  // To run the instance.
  "owners",
  "people",
  "find_people",
  "roles",
  "audit",
  "models",
  "limits",
  "features",
  "apps",
  "connections",
  "server",
  // To use it.
  "ask",
  "write",
  "automations",
  "deep_research",
  "code",
  "code_online",
  "workshop",
  "browser",
  "media",
  "connect",
  "own_models",
  "publish",
  "api",
  "share_links",
  "cards",
  "payments",
] as const;

export type Capability = (typeof CAPABILITIES)[number];

/** The part of the list that opens Administration. */
export const ADMINISTRATION: readonly Capability[] = CAPABILITIES.slice(0, CAPABILITIES.indexOf("ask"));
