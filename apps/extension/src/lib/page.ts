/** Reading the page the person chose to share, with the access the click on the extension gave. */
import { browser } from "wxt/browser";
import type { PageCapture } from "./clip";

/** Where to share from: the tab the menu was used on, or the active tab of this window. */
export interface Target {
  tabId: number;
  windowId: number;
  /** A link the person right-clicked: shared instead of the page. */
  link?: string;
  /** The selection the browser gave with the menu, used when the page cannot be read. */
  selection?: string;
}

export async function target(params: URLSearchParams): Promise<Target | null> {
  const tabId = Number(params.get("tab"));
  if (Number.isInteger(tabId) && tabId > 0) {
    return {
      tabId,
      windowId: Number(params.get("window")),
      link: params.get("link") ?? undefined,
      selection: params.get("selection") ?? undefined,
    };
  }
  const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
  return tab?.id !== undefined ? { tabId: tab.id, windowId: tab.windowId ?? -1 } : null;
}

export async function readPage(t: Target): Promise<PageCapture> {
  if (t.link) return { url: t.link, title: "", selection: "", text: "", readable: false };
  try {
    const [res] = await browser.scripting.executeScript({
      target: { tabId: t.tabId },
      func: () => ({
        url: location.href,
        title: document.title,
        selection: String(window.getSelection() ?? ""),
        text: (document.body?.innerText ?? "").slice(0, 1_000_000),
      }),
    });
    const r = res?.result as Omit<PageCapture, "readable"> | undefined;
    if (r) return { ...r, readable: true };
  } catch {
    // Browser pages, extension stores and the like: nothing can be read there.
  }
  const tab = await browser.tabs.get(t.tabId).catch(() => undefined);
  return {
    url: tab?.url ?? "",
    title: tab?.title ?? "",
    selection: t.selection ?? "",
    text: "",
    readable: false,
  };
}

/** A JPEG of the visible part of the tab's window, as a data URL. */
export async function screenshot(t: Target): Promise<string> {
  return browser.tabs.captureVisibleTab(t.windowId, { format: "jpeg", quality: 85 });
}
