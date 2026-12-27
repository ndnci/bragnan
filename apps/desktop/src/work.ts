// What Bragnan may do on this computer (ADR-0144). It is chosen here and nowhere else.
import { actOf } from "@bragnan/client/acts";
import { invoke } from "@tauri-apps/api/core";
import { make, type Child } from "./dom";

type Ask = "here" | "app" | "never";
type Allowed = { path: string; name: string; ask: Ask };
type Work = {
  host: string;
  on: boolean;
  connected: boolean;
  paused: boolean;
  trouble: string | null;
  doubt: string | null;
  folders: (Allowed & { write: boolean })[];
  programs: Allowed[];
  /** The coding agents of this computer; `ask` is null while one is not allowed. */
  agents: { id: string; name: string; ask: Ask | null; commands: boolean }[];
  /** The names of all those Bragnan can give work to. */
  known: string;
  screen: Ask | null;
  /** Why the screen cannot be seen, or what is particular here: a text of `work`. */
  screen_note: "screenMac" | "screenWayland" | null;
  screen_minutes: number;
  hands: Ask | null;
  /** Why they cannot be allowed, or what is particular here: a text of `work`. */
  hands_note: "handsMac" | "handsFirst" | "handsWayland" | null;
  broken: boolean;
  lines: { at: string; kind: string; about: string; outcome: string }[];
  changed: boolean;
  gone: number;
};

export interface Tools {
  id: string;
  trouble: string;
  busy: string;
  t: (path: string, values?: Record<string, string>) => string;
  button: (label: string, onclick: () => void, kind?: string, busy?: string) => HTMLButtonElement;
  run: (name: string, args?: Record<string, unknown>, busy?: string) => Promise<void>;
  back: () => void;
}

/** What a line of the journal is about: a path, or what was done with the mouse or the keyboard. */
function about({ kind, about }: Work["lines"][number], t: Tools["t"]) {
  const act = kind === "act" ? actOf(about) : null;
  return act
    ? make("small", {}, t(`work.acts.${act.kind}`, { ...act }))
    : make("bdi", { class: "path" }, about);
}

/** What is chosen in a list. */
function choice(label: string, now: string, all: [string, string][], change: (value: string) => void) {
  return make(
    "select",
    { ariaLabel: label, onchange: (e) => change((e.target as HTMLSelectElement).value) },
    ...all.map(([value, textContent]) => make("option", { value, textContent, selected: value === now })),
  );
}

export async function work({ id, trouble, busy, t, button, run, back }: Tools): Promise<Node[]> {
  const look = await invoke<Work>("work", { id });
  const wrong = trouble || look.trouble;
  const alert = wrong && make("p", { class: "alert", role: "alert" }, t(`errors.${wrong}`));
  const asks: [Ask, string][] = [
    ["here", t("work.asks.here")],
    ["app", t("work.asks.app")],
    ["never", t("work.asks.never")],
  ];
  const right = (one: Allowed, write: boolean | null) =>
    make(
      "li",
      { class: "right" },
      make("bdi", { class: "path" }, one.name),
      write !== null &&
        choice(
          `${t("work.may")}: ${one.name}`,
          String(write),
          [
            ["false", t("work.read")],
            ["true", t("work.write")],
          ],
          (v) => void run("work_change", { id, path: one.path, write: v === "true", ask: one.ask }),
        ),
      choice(
        `${t("work.who")}: ${one.name}`,
        one.ask,
        asks,
        (ask) => void run("work_change", { id, path: one.path, write: write ?? false, ask }),
      ),
      button(t("work.remove"), () => void run("work_remove", { id, path: one.path }), "quiet"),
    );
  const agent = (one: Work["agents"][number]) => {
    const change = (ask: string, commands: boolean) =>
      void run("work_agent", { id, agent: one.id, ask: ask === "off" ? null : ask, commands });
    return make(
      "li",
      { class: "right" },
      make("bdi", { class: "path" }, one.name),
      one.ask !== null &&
        choice(
          `${t("work.may")}: ${one.name}`,
          String(one.commands),
          [
            ["false", t("work.commandsAsked")],
            ["true", t("work.commandsAlone")],
          ],
          (v) => change(one.ask!, v === "true"),
        ),
      choice(
        `${t("work.who")}: ${one.name}`,
        one.ask ?? "off",
        [["off", t("work.asks.off")], ...asks],
        (ask) => change(ask, one.commands),
      ),
    );
  };
  const list = (label: string, rows: Child[], none: string) =>
    rows.length ? make("ul", { ariaLabel: label }, ...rows) : make("small", {}, none);

  const when = new Intl.DateTimeFormat(document.documentElement.lang, {
    dateStyle: "short",
    timeStyle: "short",
  });
  const empty = !look.folders.length && !look.programs.length && !look.screen;
  const state = !look.connected ? "connecting" : look.paused ? "paused" : empty ? "empty" : "ready";

  return [
    make(
      "header",
      {},
      make("img", { src: "/logo.png", alt: "", width: 40, height: 40 }),
      make("h1", {}, t("work.title")),
    ),
    make(
      "div",
      { class: "ways" },
      button(t("work.back"), back, "quiet"),
      button(t("tray.open"), () => void run("open", { id }), "", "open"),
    ),
    make(
      "section",
      {},
      make("p", {}, t("work.intro", { host: look.host })),
      alert || null,
      look.on
        ? make("p", { role: "status" }, t(`work.state.${state}`))
        : make("small", {}, t("work.careful")),
      look.on &&
        (look.paused
          ? button(t("work.start"), () => void run("work_pause", { on: false }), "main", "work_pause")
          : button(t("work.stop"), () => void run("work_pause", { on: true }), "danger", "work_pause")),
      look.on
        ? button(t("work.off"), () => void run("work_off", { id }), "", "work_off")
        : button(t("work.on"), () => void run("work_on", { id }), "main", "work_on"),
    ),
    ...(look.on
      ? [
          make(
            "section",
            {},
            make("h2", {}, t("work.folders")),
            make("small", {}, t("work.foldersHelp")),
            look.broken && make("p", { class: "alert", role: "alert" }, t("errors.rights")),
            list(
              t("work.folders"),
              look.folders.map((f) => right(f, f.write)),
              t("work.noFolder"),
            ),
            button(t("work.addFolder"), () => void run("work_folder", { id }), "", "work_folder"),
          ),
          make(
            "section",
            {},
            make("h2", {}, t("work.programs")),
            make("small", {}, t("work.programsHelp")),
            list(
              t("work.programs"),
              look.programs.map((p) => right(p, null)),
              t("work.noProgram"),
            ),
            look.doubt !== null &&
              make(
                "div",
                { class: "doubt", role: "alert" },
                make("bdi", { class: "path" }, look.doubt),
                make("p", { class: "careful" }, t("work.doubt")),
                button(t("home.cancel"), () => void run("work_sure", { id, yes: false })),
                button(t("work.sure"), () => void run("work_sure", { id, yes: true }), "danger", "work_sure"),
              ),
            button(t("work.addProgram"), () => void run("work_program", { id }), "", "work_program"),
            make("small", {}, t("work.neverHelp")),
          ),
          make(
            "section",
            {},
            make("h2", {}, t("work.agents")),
            make("small", {}, t("work.agentsHelp")),
            list(t("work.agents"), look.agents.map(agent), t("work.noAgent", { known: look.known })),
            look.agents.some((a) => a.ask !== null) && make("small", {}, t("work.agentsHeld")),
          ),
          make(
            "section",
            {},
            make("h2", {}, t("work.screen")),
            make("small", {}, t("work.screenHelp", { minutes: String(look.screen_minutes) })),
            look.screen_note !== null && make("p", { class: "careful" }, t(`work.${look.screen_note}`)),
            look.screen_note !== "screenMac" &&
              choice(
                t("work.screen"),
                look.screen ?? "off",
                [["off", t("work.asks.off")], ...asks],
                (ask) => void run("work_screen", { id, ask: ask === "off" ? null : ask }),
              ),
          ),
          make(
            "section",
            {},
            make("h2", {}, t("work.hands")),
            make("small", {}, t("work.handsHelp", { minutes: String(look.screen_minutes) })),
            look.screen === "here" && make("small", {}, t("work.handsHere")),
            look.hands_note !== null && make("p", { class: "careful" }, t(`work.${look.hands_note}`)),
            look.hands_note !== "handsMac" &&
              look.hands_note !== "handsFirst" &&
              choice(
                t("work.hands"),
                look.hands ?? "off",
                // Somebody is always asked, and where the screen is asked for: each step shows it.
                [
                  ["off", t("work.asks.off")],
                  ...asks.filter(([ask]) => ask === "here" || (ask === "app" && look.screen !== "here")),
                ],
                (ask) => void run("work_hands", { id, ask: ask === "off" ? null : ask }),
              ),
          ),
        ]
      : []),
    make(
      "section",
      { ariaBusy: String(busy !== "") },
      make("h2", {}, t("work.journal")),
      make("small", {}, t("work.journalHelp")),
      look.changed && make("p", { class: "alert", role: "alert" }, t("work.changed")),
      look.gone > 0 && make("small", {}, t("work.gone", { count: String(look.gone) })),
      look.lines.length > 0
        ? make(
            "ol",
            { class: "journal" },
            ...look.lines.map((l) =>
              make(
                "li",
                {},
                make("span", {}, `${t(`work.did.${l.kind}`)} · ${t(`work.outcomes.${l.outcome}`)}`),
                make("time", { dateTime: l.at }, when.format(new Date(l.at))),
                l.about !== "" && about(l, t),
              ),
            ),
          )
        : make("small", {}, t("work.nothing")),
    ),
  ];
}
