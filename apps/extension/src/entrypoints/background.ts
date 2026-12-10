/**
 * The "Share with my agent" menu. A click on it gives the extension access to that tab (activeTab);
 * the share window then reads the page only after the person opens it, and sends nothing until
 * they choose.
 */
import { browser } from "wxt/browser";
import { defineBackground } from "wxt/utils/define-background";

const MENU = "bragnan-share";

export default defineBackground(() => {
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
