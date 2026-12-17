import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/** A window with just what the module uses. */
function browser(hash: string) {
  const handlers = new Set<() => void>();
  const session = new Map<string, string>();
  const location = { hash, pathname: "/setup", search: "" };
  vi.stubGlobal("window", {
    location,
    addEventListener: (_: string, h: () => void) => handlers.add(h),
    removeEventListener: (_: string, h: () => void) => handlers.delete(h),
  });
  vi.stubGlobal("history", { state: null, replaceState: () => (location.hash = "") });
  vi.stubGlobal("sessionStorage", {
    getItem: (k: string) => session.get(k) ?? null,
    setItem: (k: string, v: string) => session.set(k, v),
    removeItem: (k: string) => session.delete(k),
  });
  return {
    location,
    session,
    open(next: string) {
      location.hash = next;
      handlers.forEach((h) => h());
    },
  };
}
const load = async () => (await import("./setupLink")).setupLink;

describe("setup link", () => {
  beforeEach(() => vi.resetModules());
  afterEach(() => vi.unstubAllGlobals());

  it("takes the token out of the address bar and keeps it across a reload", async () => {
    const b = browser("#token=bgb_one");
    expect((await load()).get().token).toBe("bgb_one");
    expect(b.location.hash).toBe("");
    vi.resetModules(); // a reload: the module starts again, the tab's storage stays
    expect((await load()).get().token).toBe("bgb_one");
  });

  it("uses a link opened later in the same tab", async () => {
    const b = browser("");
    const link = await load();
    const changed = vi.fn();
    link.subscribe(changed);
    expect(link.get().token).toBe("");
    b.open("#token=bgb_two");
    expect(changed).toHaveBeenCalledOnce();
    expect(link.get().token).toBe("bgb_two");
    b.open("#token=bgb_three");
    expect(link.get().token).toBe("bgb_three");
  });

  it("keeps nothing once the instance is created", async () => {
    const b = browser("#token=bgb_one");
    const link = await load();
    link.get();
    link.forget();
    expect(link.get().token).toBe("");
    expect(b.session.size).toBe(0);
  });
});
