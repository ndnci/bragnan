/** Where people get help and say what is wrong or missing. */
export const SUPPORT = {
  discord: "https://discord.gg/mxJagshw8j",
  issues: "https://github.com/ndnci/bragnan/issues",
  /** A security problem is told in private. */
  security: "https://github.com/ndnci/bragnan/security/advisories/new",
  /** Where people give to the project, once or every month. */
  sponsor: "https://github.com/sponsors/ndnci",
} as const;

/** Where the project gives its news, and where people talk about it. Names of services: nothing to translate. */
export const FOLLOW = [
  { id: "reddit", name: "Reddit", url: "https://www.reddit.com/r/bragnan/" },
  { id: "x", name: "X", url: "https://x.com/bragnan_" },
  { id: "facebook", name: "Facebook", url: "https://www.facebook.com/bragnan.agent" },
  { id: "youtube", name: "YouTube", url: "https://www.youtube.com/@bragnan_official" },
] as const;
