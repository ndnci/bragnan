// Links sent before screens had their own address (ADR-0081): `/?task=<id>` in an email from last
// month still opens that task.

const OLD: Record<string, string> = {
  task: "/tasks/",
  automation: "/automations/",
  file: "/files/",
  app: "/apps/",
  subject: "/inbox/",
};

/** The address an old link means, not yet checked (`routeOf` does it), or null. */
export function oldLink(address: string): string | null {
  if (!address.startsWith("/?")) return null;
  const query = new URLSearchParams(address.slice(2));
  for (const [kind, path] of Object.entries(OLD)) {
    const id = query.get(kind);
    if (id && /^[a-z0-9.-]{1,200}$/i.test(id)) return path + id;
  }
  return null;
}
