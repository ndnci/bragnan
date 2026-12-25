// The band shown while Bragnan uses the mouse and the keyboard (ADR-0147).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { make } from "./dom";
import "./style.css";
import { say, type Texts } from "./view";

Object.freeze(Object.prototype);

type Says = { locale: string; texts: Texts; host: string; keys: string | null };

const page = document.querySelector("main")!;

async function draw() {
  const says = await invoke<Says | null>("hands");
  if (!says) return;
  const t = (path: string, values?: Record<string, string>) => say(says.texts, path, values);
  document.documentElement.lang = says.locale;
  document.documentElement.dir = says.locale === "ar" ? "rtl" : "ltr";
  // The whole band is taken by the mouse, to be put elsewhere: what it covers is told in the page's own words.
  page.setAttribute("data-tauri-drag-region", "deep");
  page.replaceChildren(
    make("img", { src: "/logo.png", alt: "", width: 28, height: 28 }),
    make(
      "div",
      { role: "status" },
      make("strong", {}, t("hands.using")),
      make("small", {}, says.keys ? t("hands.keys", { host: says.host, keys: says.keys }) : says.host),
    ),
    make("button", {
      type: "button",
      class: "danger",
      textContent: t("hands.stop"),
      onclick: () => void invoke("hands_off"),
    }),
  );
  // Nothing is done with the mouse before the button that stops it is on the screen.
  requestAnimationFrame(() => requestAnimationFrame(() => void invoke("hands_shown")));
}

void listen("changed", () => void draw());
void draw();
