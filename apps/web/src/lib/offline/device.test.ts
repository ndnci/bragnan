import { beforeEach, expect, it, vi } from "vitest";

const { forgotten, dropped } = vi.hoisted(() => ({ forgotten: vi.fn(), dropped: vi.fn() }));
vi.mock("./copies", () => ({
  Copies: class {
    forget = forgotten;
  },
}));
vi.mock("./shell", () => ({ dropShell: dropped }));
vi.mock("./store", () => ({ Device: class {} }));

import { keeps, setKeeps, setOffered } from "./device";

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, v),
    removeItem: (k: string) => void kept.delete(k),
  });
  vi.stubGlobal("window", {
    isSecureContext: true,
    indexedDB: {},
    caches: {},
    matchMedia: () => ({ matches: false }),
  });
  vi.stubGlobal("navigator", { serviceWorker: {} });
  forgotten.mockClear();
  dropped.mockClear();
});

it("keeps nothing in a tab until the person says so", async () => {
  expect(keeps()).toBe(false);
  await setKeeps(true);
  expect(keeps()).toBe(true);
});

it("forgets everything once an administrator turned it off, and comes back as the person chose", async () => {
  await setKeeps(true);
  await setOffered(true);
  expect(forgotten).not.toHaveBeenCalled();
  await setOffered(false);
  expect(keeps()).toBe(false);
  expect([forgotten.mock.calls.length, dropped.mock.calls.length]).toEqual([1, 1]);
  // Said at each opening, done once.
  await setOffered(false);
  expect(forgotten).toHaveBeenCalledTimes(1);
  await setOffered(true);
  expect(keeps()).toBe(true);
});
