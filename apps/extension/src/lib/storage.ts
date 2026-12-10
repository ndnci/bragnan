/**
 * Paired instances and tokens, in the extension's local storage. Browsers keep it in the profile,
 * readable by nothing but this extension; tokens are short-lived and refresh tokens single use.
 */
import { browser } from "wxt/browser";
import type { KeyValueStore } from "@bragnan/client";

export const extensionStore: KeyValueStore = {
  async get(key) {
    const v = (await browser.storage.local.get(key))[key];
    return typeof v === "string" ? v : null;
  },
  async set(key, value) {
    await browser.storage.local.set({ [key]: value });
  },
  async remove(key) {
    await browser.storage.local.remove(key);
  },
};
