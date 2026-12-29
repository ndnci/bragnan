// Bragnan itself on this computer (ADR-0231): what it needs, its installation, then its state.
import { invoke } from "@tauri-apps/api/core";
import { make, type Child } from "./dom";
import type { Choices, Look, Needs } from "./view";

type Say = (path: string, values?: Record<string, string>) => string;
type Press = (label: string, onclick: () => void, kind?: string, busy?: string) => HTMLElement;
type Run = (name: string, args?: Record<string, unknown>, busy?: string) => Promise<void>;

type With = {
  look: Look;
  t: Say;
  button: Press;
  run: Run;
  /** Draws the page again. */
  again: () => void;
  alert: Child;
};

/** What the person is doing here, kept while the page is drawn again. */
const mine = {
  open: false,
  needs: null as Needs | null,
  choices: null as Choices | null,
  removing: false,
  phone: false,
};

export const installing = () => mine.open;
export const removingIt = () => mine.removing;

/** For who has no Bragnan: this computer can have one. */
export function offer({ t, button, again }: With): HTMLElement {
  return make(
    "section",
    {},
    make("h2", {}, t("here.ask")),
    make("p", {}, t("here.askWhat")),
    button(t("here.open"), () => {
      mine.open = true;
      mine.needs = null;
      again();
      void invoke<Needs>("here_needs")
        .then((needs) => (mine.needs = needs))
        .catch(() => (mine.open = false))
        .finally(again);
    }),
  );
}

/** Before anything is changed: what it needs, and what to install with it. */
export function before({ look, t, button, run, again, alert }: With): HTMLElement {
  const { here } = look;
  const needs = mine.needs;
  const choices = (mine.choices ??= { ...here.choices });
  const tick = (name: keyof Choices) =>
    make(
      "label",
      { class: "option" },
      make("input", {
        type: "checkbox",
        id: `here-${name}`,
        checked: choices[name],
        onchange: (e) => (choices[name] = (e.target as HTMLInputElement).checked),
      }),
      make("span", {}, t(`here.choices.${name}`), make("small", {}, t(`here.choices.${name}Help`))),
    );
  const back = () => ((mine.open = false), again());
  return make(
    "section",
    {},
    make("h1", {}, t("here.title")),
    make("p", {}, t("here.what")),
    make("p", {}, t(`here.how.${here.system}`)),
    here.system === "mac" && make("p", { class: "careful" }, t("here.trial")),
    make("p", {}, t(here.system === "linux" ? "here.onLinux" : "here.on")),
    needs !== null &&
      needs.memory_gb !== null &&
      needs.free_gb !== null &&
      make(
        "p",
        {},
        t("here.needs", {
          memory: String(needs.memory_gb),
          free: String(needs.free_gb),
          least: String(needs.least_free_gb),
        }),
      ),
    needs?.why_not
      ? make("div", { class: "alert", role: "alert" }, make("p", {}, t(`errors.${needs.why_not}`)))
      : needs !== null &&
          needs.little_memory &&
          make("p", { class: "careful" }, t("here.little", { good: String(needs.good_memory_gb) })),
    needs !== null &&
      needs.why_not === null &&
      make(
        "fieldset",
        {},
        make("legend", {}, t("here.choose")),
        make("small", {}, t("here.chooseWhat")),
        ...(["search", "programs", "meaning", "voice", "count"] as const).map(tick),
      ),
    alert,
    needs !== null &&
      needs.why_not === null &&
      button(
        t("here.install"),
        () => {
          mine.open = false;
          void run("here_install", { choices });
        },
        "main",
        "here_install",
      ),
    button(t("home.cancel"), back),
  );
}

/** How the installation goes, or how the Bragnan of this computer is. */
export function state({ look, t, button, run, again, alert }: With): HTMLElement | null {
  const { here } = look;
  const now = here.now;
  const said = (text: string | null) => text !== null && make("code", {}, text);
  switch (now.is) {
    case "none":
      return null;
    case "installing": {
      const at = now.parts.indexOf(now.part);
      return make(
        "section",
        {},
        make("h2", {}, t("here.installing")),
        make(
          "p",
          { role: "status" },
          t("here.step", {
            at: String(at + 1),
            all: String(now.parts.length),
            part: t(`here.parts.${now.part}`),
          }),
        ),
        make("progress", { value: at + 0.5, max: now.parts.length, ariaLabel: t("here.installing") }),
        make("small", {}, t("here.leave")),
      );
    }
    case "restart":
      return make(
        "section",
        {},
        make("h2", { role: "status" }, t("here.restart")),
        make("p", {}, t("here.restartWhat")),
        alert,
        button(t("here.restartNow"), () => void run("here_restart"), "main", "here_restart"),
      );
    case "failed":
      return make(
        "section",
        {},
        make("h2", {}, t("here.failed")),
        make("div", { class: "alert", role: "alert" }, make("p", {}, t(`errors.${now.why}`)), said(now.said)),
        make("small", {}, t("here.failedWhat")),
        alert,
        button(t("here.again"), () => void run("here_install", { choices: null }), "main", "here_install"),
        now.said !== null && button(t("here.log"), () => void run("here_log")),
        button(t("here.hide"), () => void run("here_later")),
      );
    case "account":
      return make(
        "section",
        {},
        make("h2", { role: "status" }, t("here.account")),
        make("p", {}, t("here.accountWhat")),
        alert,
        button(t("here.accountOpen"), () => void run("here_account"), "main", "here_account"),
      );
    default:
      return running();
  }

  function running() {
    if (mine.removing)
      return make(
        "section",
        {},
        // On Linux, what it holds stays.
        make("h2", {}, t(here.system === "linux" ? "here.remove" : "here.removeSure")),
        make("p", {}, t(`here.removeWhat.${here.system}`)),
        button(t("home.cancel"), () => ((mine.removing = false), again()), "main"),
        button(
          t("here.removeYes"),
          () => ((mine.removing = false), void run("here_remove")),
          "danger",
          "here_remove",
        ),
      );
    const line = {
      starting: () => t("here.starting"),
      running: () => t("here.running"),
      stopped: () => t("here.stopped"),
      copying: () => t("here.copying"),
      opening: () => t("here.phoneOpening"),
      removing: () => t("here.removing"),
    }[now.is as "running"]();
    const on = now.is === "running";
    return make(
      "section",
      {},
      make("h2", {}, t("here.yours")),
      make("p", { role: "status" }, line),
      alert,
      alert !== false && said(here.said),
      here.outside !== null && make("p", {}, t("here.phoneAt", { address: here.outside })),
      here.copy !== null && make("p", {}, t("here.copied", { path: here.copy })),
      on &&
        look.apart &&
        look.waiting === null &&
        button(t("here.connect"), () => void run("connect", { address: here.address }), "main", "connect"),
      on && button(t("here.browser"), () => void run("here_open")),
      now.is === "stopped" && button(t("here.start"), () => void run("here_start"), "main", "here_start"),
      on &&
        mine.phone &&
        make(
          "div",
          { class: "field" },
          make("small", {}, t("here.phoneWhat")),
          button(
            t("here.phoneYes"),
            () => ((mine.phone = false), void run("here_phone", { on: true })),
            "main",
          ),
          button(t("home.cancel"), () => ((mine.phone = false), again())),
        ),
      on &&
        !mine.phone &&
        (here.outside === null
          ? button(t("here.phone"), () => ((mine.phone = true), again()))
          : button(t("here.phoneOff"), () => void run("here_phone", { on: false }))),
      on &&
        make(
          "div",
          { class: "field" },
          button(t("here.copy"), () => void run("here_copy")),
          make("small", {}, t("here.copyWhat")),
        ),
      (on || now.is === "stopped") &&
        button(t("here.remove"), () => ((mine.removing = true), again()), "quiet"),
    );
  }
}
