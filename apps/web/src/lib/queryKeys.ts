// Query keys shared by the client hooks (api.ts) and the server prefetch (server.ts). This module
// has no "use client": a server component must read the real values, not client references.

export const keys = {
  me: ["me"] as const,
  setup: ["setup-status"] as const,
  sessions: ["sessions"] as const,
};

export const providerKeys = {
  list: ["providers"] as const,
  catalog: ["providers", "catalog"] as const,
  subscriptions: ["providers", "subscriptions"] as const,
  sharing: (id: string) => ["providers", "sharing", id] as const,
};

export const inboxKeys = {
  all: ["inbox"] as const,
  list: ["inbox", "list"] as const,
  count: ["inbox", "count"] as const,
  subjects: ["inbox", "subjects"] as const,
  subject: (id: string) => ["inbox", "subject", id] as const,
  reminders: ["inbox", "reminders"] as const,
};
