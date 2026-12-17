/**
 * The setup link of a new instance: `/setup#token=…`. The fragment never reaches a server, and it
 * leaves the address bar as soon as it is read. What it held stays in this tab only, so changing
 * the language or reloading the page does not lose it, and a link opened later in the same tab
 * replaces it.
 */
const KEY = "bragnan.setup";
const listeners = new Set<() => void>();

export interface SetupLink {
  token: string;
  /** How a sign-in at the provider ended, when it came back here. */
  outcome: string;
}
const none: SetupLink = { token: "", outcome: "" };
let current: SetupLink | undefined;

function stored(): string {
  try {
    return sessionStorage.getItem(KEY) ?? "";
  } catch {
    return ""; // storage is blocked: the link still works until the page is reloaded
  }
}

function store(token: string) {
  try {
    if (token) sessionStorage.setItem(KEY, token);
    else sessionStorage.removeItem(KEY);
  } catch {
    // Same as above.
  }
}

function read(): SetupLink {
  const p = new URLSearchParams(window.location.hash.slice(1));
  const token = p.get("token");
  const outcome = p.get("oidc");
  if (token) store(token);
  if (token !== null || outcome !== null)
    history.replaceState(history.state, "", window.location.pathname + window.location.search);
  return { token: token || current?.token || stored(), outcome: outcome ?? current?.outcome ?? "" };
}

function onHashChange() {
  if (!/[#&](token|oidc)=/.test(window.location.hash)) return;
  current = read();
  listeners.forEach((l) => l());
}

export const setupLink = {
  get: (): SetupLink => (current ??= read()),
  getServer: () => none,
  subscribe(listener: () => void) {
    if (listeners.size === 0) window.addEventListener("hashchange", onHashChange);
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) window.removeEventListener("hashchange", onHashChange);
    };
  },
  /** Once the instance is created, nothing of the link is kept. */
  forget() {
    current = none;
    store("");
  },
};
