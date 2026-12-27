// The band that listens while the person dictates in another program (ADR-0206). It has the microphone and nothing else:
// what it heard goes to the app, which has it written by the person's own Bragnan and types it.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { make } from "./dom";
import { open, type Sound } from "./sound";
import "./style.css";
import { say, type Texts } from "./view";

Object.freeze(Object.prototype);

type Says = {
  locale: string;
  texts: Texts;
  phase: "rest" | "opens" | "listens" | "writes" | "shows";
  turn: number;
  host: string;
  words: string | null;
  trouble: string | null;
};

/** Under this, nobody spoke: a service that is given silence invents words. */
const SILENCE = 0.004;

const page = document.querySelector("main")!;
const bar = make("i", {});
let sound: Sound | null = null;
/** The dictation whose microphone was asked for. */
let turn = 0;
let clock = 0;

const loud = (level: number) => {
  // What is said softly is seen too.
  bar.style.transform = `scaleX(${Math.min(1, Math.sqrt(level) * 1.6).toFixed(3)})`;
};

/** WebKit opens no microphone for a page that is not on a screen yet. */
const seen = () =>
  document.visibilityState === "visible"
    ? Promise.resolve()
    : new Promise<void>((done) => {
        document.addEventListener("visibilitychange", () => done(), { once: true });
        setTimeout(done, 1500);
      });

async function begin(asked: number) {
  turn = asked;
  sound?.stop();
  sound = null;
  loud(0);
  try {
    await seen();
    const opened = await open(loud);
    // Ended meanwhile: nothing is kept of it.
    if (turn !== asked || !(await invoke<boolean>("dictation_began", { turn: asked }))) opened.stop();
    else sound = opened;
  } catch (e) {
    const denied = e instanceof DOMException && e.name === "NotAllowedError";
    await invoke("dictation_failed", { turn: asked, code: denied ? "denied" : "no_microphone" });
  }
}

async function give(asked: number, heard: Sound) {
  const quiet = heard.loudest() < SILENCE;
  const file = heard.stop();
  if (quiet) return invoke("dictation_failed", { turn: asked, code: "nothing" });
  return invoke("dictated", file, { headers: { turn: String(asked) } });
}

function show(says: Says) {
  const t = (path: string, values?: Record<string, string>) => say(says.texts, path, values);
  document.documentElement.lang = says.locale;
  document.documentElement.dir = says.locale === "ar" ? "rtl" : "ltr";
  const button = (label: string, command: string, kind = "") =>
    make("button", {
      type: "button",
      class: kind,
      textContent: t(label),
      onclick: () => void invoke(command),
    });
  const logo = make("img", { src: "/logo.png", alt: "", width: 28, height: 28 });
  page.className = says.words === null ? "" : "words";
  clearInterval(clock);
  if (says.phase === "rest") return page.replaceChildren();
  if (says.words !== null) {
    const words = make("textarea", { readOnly: true, value: says.words, ariaLabel: t("dictation.words") });
    const copied = make("small", { role: "status" });
    return page.replaceChildren(
      words,
      make(
        "footer",
        {},
        copied,
        button("dictation.close", "dictation_cancel"),
        make("button", {
          type: "button",
          class: "main",
          textContent: t("dictation.copy"),
          onclick: () => {
            const done = () => (copied.textContent = t("dictation.copied"));
            navigator.clipboard.writeText(words.value).then(done, () => {
              // Where the page may not write there by itself: what is selected in it is copied.
              words.select();
              if (document.execCommand("copy")) done();
            });
          },
        }),
      ),
    );
  }
  if (says.trouble !== null)
    return page.replaceChildren(
      logo,
      make("p", { role: "alert" }, t(`dictation.troubles.${says.trouble}`)),
      make(
        "div",
        { class: "buttons" },
        says.trouble === "no_voice" && button("dictation.settings", "dictation_settings", "main"),
        button("dictation.close", "dictation_cancel"),
      ),
    );
  const listens = says.phase === "listens";
  const time = make("small", {}, listens ? "0:00" : t("dictation.to", { host: says.host }));
  if (listens) {
    const began = Date.now();
    clock = window.setInterval(() => {
      const s = Math.floor((Date.now() - began) / 1000);
      time.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
    }, 500);
  }
  page.replaceChildren(
    logo,
    make(
      "div",
      {},
      make("strong", { role: "status" }, t(`dictation.${says.phase}`)),
      listens ? make("div", { class: "level", ariaHidden: "true" }, bar) : time,
    ),
    make(
      "div",
      { class: "buttons" },
      listens && time,
      button("dictation.cancel", "dictation_cancel"),
      listens && button("dictation.done", "dictation_done", "main"),
    ),
  );
}

async function draw() {
  const says = await invoke<Says>("dictation");
  show(says);
  if (says.phase === "opens" && says.turn !== turn) return begin(says.turn);
  if (says.phase === "writes" && sound) {
    const heard = sound;
    sound = null;
    return give(says.turn, heard);
  }
  if (says.phase === "rest" || says.phase === "shows") {
    sound?.stop();
    sound = null;
  }
}

const drawn = () => void draw().catch(() => {});
void listen("changed", drawn).then(drawn);
