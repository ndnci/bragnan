import type { Brand } from "./brandLogos";

/**
 * Which logo stands for what the app names: a model provider, a payment network, the assistant an
 * import comes from, the browser of a device. A service Simple Icons does not carry is `null` and
 * gets a tile with its first letter (`components/BrandLogo.tsx`), never a made-up logo.
 */

/** By the provider's kind (`crates/providers/src/catalog.rs`). */
export const providerBrands: Record<string, Brand | null> = {
  openai: "openai",
  chatgpt: "openai",
  anthropic: "anthropic",
  gemini: "gemini",
  deepseek: "deepseek",
  mistral: "mistral",
  openrouter: "openrouter",
  vercel: "vercel",
  opencode_zen: "opencode",
  opencode_go: "opencode",
  huggingface: "huggingface",
  xai: null,
  moonshot: "moonshot",
  zai: null,
  minimax: "minimax",
  cohere: null,
  groq: null,
  cerebras: null,
  together: null,
  fireworks: null,
  deepinfra: null,
  nvidia: "nvidia",
  novita: null,
  venice: null,
  ollama: "ollama",
  ollama_cloud: "ollama",
  scaleway: "scaleway",
  ovhcloud: "ovh",
  nebius: null,
  fal: null,
  replicate: "replicate",
  bfl: null,
  stability: null,
  elevenlabs: "elevenlabs",
  runway: null,
  luma: null,
  ideogram: null,
  recraft: null,
};

/** Not services: a server of one's own, and the offline model of the demo. They get an icon. */
export const UNBRANDED_PROVIDERS = ["openai_compatible", "local_models", "fake"] as const;

/** By the card's network (`vault.brands`). */
export const cardBrands: Record<string, Brand | null> = {
  visa: "visa",
  mastercard: "mastercard",
  amex: "amex",
  discover: "discover",
  jcb: "jcb",
  diners: "diners",
  unionpay: null,
  maestro: null,
};

/** By the assistant an import comes from (`agentImports.platforms`). */
export const assistantBrands: Record<string, Brand | null> = {
  openclaw: null,
  hermes: null,
  claude_code: "claude",
  chatgpt: "openai",
  claude: "claude",
  gemini: "gemini",
  grok: null,
  deepseek: "deepseek",
  mistral: "mistral",
  perplexity: "perplexity",
  openbot: null,
  // One Bragnan does not know (ADR-0181).
  other: null,
  nanobot: null,
  zeroclaw: null,
  nullclaw: null,
  picoclaw: null,
  nanoclaw: null,
  open_webui: null,
  librechat: null,
  lobehub: null,
  anythingllm: null,
  khoj: null,
  goose: null,
  jan: null,
  chatbox: null,
};

/** The browser in a device's name or user agent ("Firefox on Linux"), when it says one. */
export function browserBrand(name: string | null | undefined): Brand | null {
  if (!name) return null;
  if (/\bEdg(e|\/|A\/|iOS\/)/.test(name)) return "edge";
  if (/\b(Firefox|FxiOS)\b/.test(name)) return "firefox";
  // Other browsers made from Chrome say its name too: they keep the plain icon.
  if (/\b(OPR|Opera|SamsungBrowser|Vivaldi|YaBrowser|HeadlessChrome)\b/.test(name)) return null;
  if (/\b(Chrome|CriOS)\b/.test(name)) return "chrome";
  if (/\bSafari\b/.test(name) && !/Android/.test(name)) return "safari";
  return null;
}

/** By the name of the search service (`SearchService` in `crates/core/src/config.rs`). */
export const searchBrands: Record<string, Brand | null> = {
  searxng: "searxng",
  brave: "brave",
  tavily: null,
  exa: null,
  kagi: "kagi",
  firecrawl: null,
  perplexity: "perplexity",
  serper: null,
};
