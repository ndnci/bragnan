// The window that asks before Bragnan does something on this computer (ADR-0144).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { make } from "./dom";
import "./style.css";
import { say, type Texts } from "./view";

Object.freeze(Object.prototype);

type Asked = {
  locale: string;
  texts: Texts;
  number: number;
  others: number;
  question: {
    host: string;
    kind: string;
    paths: string[];
    words: string | null;
    args: string[];
    starts_in: string | null;
    text: string | null;
    lines: number | null;
    size: number | null;
    /** What is done first with the mouse or the keyboard, and on what. */
    act: string | null;
    first: string | null;
    /** The coding agent it is about, by its name. */
    agent: string | null;
    outside: boolean;
    minutes: number;
    /** The minutes a yes holds for the rest of the request. */
    holds: number | null;
  };
};

/** A window that comes under the hands of somebody who types or clicks must not take that for a yes. */
const WAITS = 1200;
const page = document.querySelector("main")!;
let shown = -1;

async function draw() {
  const asked = await invoke<Asked | null>("question");
  if (!asked || asked.number === shown) return;
  shown = asked.number;
  const { question: q, number } = asked;
  const t = (path: string, values?: Record<string, string>) => say(asked.texts, path, values);
  document.documentElement.lang = asked.locale;
  document.documentElement.dir = asked.locale === "ar" ? "rtl" : "ltr";
  const answer = (yes: boolean) => {
    for (const b of [no, yes_]) b.disabled = true;
    void invoke("answer", { number, yes });
  };
  const no = make("button", { type: "button", textContent: t("ask.no"), onclick: () => answer(false) });
  const yes_ = make("button", {
    type: "button",
    class: "main",
    textContent: t("ask.yes"),
    disabled: true,
    onclick: () => answer(true),
  });
  setTimeout(() => {
    if (shown === number) yes_.disabled = false;
  }, WAITS);
  const count = (n: number) => new Intl.NumberFormat(asked.locale).format(n);
  // How many things it is about comes before them.
  const many = q.paths.length > 1;
  // What the text of a question is: that of a file, a work given to a coding agent, or what this agent says.
  const text = q.kind === "code" ? "task" : q.kind === "step_run" ? "command" : q.agent ? "itsWords" : "text";
  const part = (label: string, ...lines: string[]) =>
    lines.length > 0 &&
    make("div", {}, make("small", {}, label), ...lines.map((line) => make("bdi", { class: "path" }, line)));
  page.replaceChildren(
    make(
      "header",
      {},
      make("img", { src: "/logo.png", alt: "", width: 40, height: 40 }),
      make("h1", {}, t("ask.title", { host: q.host })),
    ),
    make(
      "section",
      { class: "asked" },
      make("h2", {}, t(`ask.${q.kind}`, { agent: q.agent ?? "" })),
      q.kind === "code" && make("p", {}, t("ask.codeHelp", { agent: q.agent ?? "" })),
      (q.kind === "look" || q.kind === "act") && make("p", {}, t(`ask.${q.kind}Help`)),
      q.holds !== null && make("p", {}, t("ask.holds", { minutes: String(q.holds) })),
      q.act !== null && part(t(`ask.first.${q.act}`), q.first ?? ""),
      many && make("small", {}, t("ask.count", { count: count(q.paths.length) })),
      ...q.paths.map((path) => make("bdi", { class: "path" }, path)),
      q.words !== null && part(t("ask.words"), q.words),
      part(t("ask.args"), ...q.args.map((arg) => `"${arg}"`)),
      q.starts_in !== null && part(t("ask.startsIn"), q.starts_in),
      // How many lines there are: a text that scrolls does not show its end.
      q.text !== null &&
        make(
          "div",
          {},
          q.act !== "type" && make("small", {}, t(`ask.${text}`)),
          q.lines !== null &&
            text !== "itsWords" &&
            make("small", {}, t("ask.lines", { lines: count(q.lines) })),
          make("pre", { tabIndex: 0 }, q.text),
        ),
      q.text === null && q.size !== null && make("small", {}, t("ask.size", { size: count(q.size) })),
    ),
    q.outside ? make("p", { class: "careful" }, t("ask.outside")) : "",
    make("div", { class: "answers" }, no, yes_),
    make("footer", {}, t("ask.ends", { minutes: String(q.minutes) })),
  );
  no.focus();
}

void listen("changed", () => void draw());
void draw();
