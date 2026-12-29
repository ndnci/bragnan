/**
 * What a device may keep to be read without a connection (ADR-0245): a closed list of reads. What is not here is
 * never written on the device: the vault, the bank, health, passwords and keys, the administration, private requests.
 */

const ID = "[0-9a-f-]{36}";

const KEPT = [
  // The home screen.
  "me",
  "setup/status",
  "providers",
  "providers/catalog",
  "workspaces",
  "features",
  // Requests and their answers.
  "runs/(board|recent|topics)",
  `runs/${ID}(/(topic|answer|sources|links))?`,
  // What waits for the person, and what they were told.
  "notifications(/count)?",
  "subjects",
  "approvals",
  "proposals",
  "reminders",
  // Tasks, goals, what is planned.
  `tasks(/${ID}(/events)?)?`,
  "task-(lists|labels)",
  "goals",
  "automations(/calendar)?",
  "calendar/(accounts|events)",
  // The names of the files, never what is in them.
  "files",
].map((path) => new RegExp(`^/api/v1/${path}$`));

/** Whether the answer to a read of this address may be kept. */
export function mayKeep(pathname: string): boolean {
  return KEPT.some((path) => path.test(pathname));
}

/** An answer that is private all the same: a private request read by its address. */
export function isPrivate(body: unknown): boolean {
  return typeof body === "object" && body !== null && "private" in body && !!body.private;
}

/**
 * What is read beside a request (its answer, its topic…) does not say whether it is private: the address of the
 * request itself, whose copy says that it is not.
 */
export function requestOf(pathname: string): string | null {
  return new RegExp(`^(/api/v1/runs/${ID})/`).exec(pathname)?.[1] ?? null;
}
