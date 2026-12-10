/** What the extension's screens share: the paired instances and how pairing is opened. */
import { browser } from "wxt/browser";
import { Instances } from "@bragnan/client";
import { extensionStore } from "../lib/storage";

/** Development and test builds also reach plain-HTTP instances. */
export const allowHttp = import.meta.env.DEV || import.meta.env.WXT_BRAGNAN_ALLOW_HTTP === "true";

export const store = new Instances(extensionStore);

export const params = new URLSearchParams(location.search);

/** Opens pairing in a tab: a popup closes when the browser asks for a permission. */
export function openPairing() {
  void browser.tabs.create({ url: browser.runtime.getURL("/popup.html?pair=1") });
  if (!params.has("pair")) window.close();
}
