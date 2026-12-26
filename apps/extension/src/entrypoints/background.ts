/**
 * The "Share with Bragnan" menu. A click on it gives the extension access to that tab (activeTab);
 * the share window then reads the page only after the person opens it, and sends nothing until
 * they choose.
 */
import { browser } from "wxt/browser";
import { defineBackground } from "wxt/utils/define-background";
import { change, changed, connect, disconnect, stop, type Message } from "../lib/hands";

const MENU = "bragnan-share";
/** Opens the connection again when the browser ended it with the background. */
const AWAKE = "bragnan-hands";

/**
 * Bragnan in this browser (ADR-0169). What runs in a page can only stop everything; what is allowed, and the answers of
 * the person, come from the windows of the extension.
 */
function actInThisBrowser() {
  browser.runtime.onMessage.addListener((m: Message, from) => {
    const own = from.url?.startsWith(browser.runtime.getURL("/"));
    if (m.bragnan === "stop") {
      stop();
      void change((h) => ({ ...h, paused: true })).then(changed);
    }
    if (own && m.bragnan === "changed") void changed();
    if (own && m.bragnan === "disconnect") void disconnect();
  });
  // Without an end on purpose: one light request a minute, only where it is connected, and nothing left behind.
  void browser.alarms.create(AWAKE, { periodInMinutes: 1 });
  browser.alarms.onAlarm.addListener((a) => {
    if (a.name === AWAKE) void connect();
  });
  browser.runtime.onStartup.addListener(() => void connect());
  void connect();
}

export default defineBackground(() => {
  actInThisBrowser();
  browser.runtime.onInstalled.addListener(() => {
    browser.contextMenus.create({
      id: MENU,
      title: browser.i18n.getMessage("menu"),
      contexts: ["page", "selection", "link", "image"],
    });
  });

  browser.contextMenus.onClicked.addListener((info, tab) => {
    if (info.menuItemId !== MENU || tab?.id === undefined) return;
    const q = new URLSearchParams({ tab: String(tab.id), window: String(tab.windowId ?? -1) });
    if (info.linkUrl) q.set("link", info.linkUrl);
    else if (info.srcUrl) q.set("link", info.srcUrl);
    if (info.selectionText) q.set("selection", info.selectionText.slice(0, 10_000));
    void browser.windows.create({
      url: browser.runtime.getURL(`/popup.html?${q.toString()}`),
      type: "popup",
      width: 420,
      height: 680,
    });
  });
});
