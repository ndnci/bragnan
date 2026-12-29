// The only page the app carries: connecting this computer to an instance, and the options of this computer.
// Everything else is the instance itself, in a window of its own (ADR-0143).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { make } from "./dom";
import "./style.css";
import * as here from "./here";
import { about, beingMade, keysOf, say, shortcutNote, type Look } from "./view";
import { work } from "./work";

// Nothing changes what every object has. Here and not with `freezePrototype` of Tauri: that one also reaches the
// windows of the instances, whose page then does not start.
Object.freeze(Object.prototype);

const page = document.querySelector("main")!;
const mac = navigator.userAgent.includes("Mac");

/** What the person is doing here, kept while the page is drawn again. */
const mine = {
  address: "",
  code: "",
  another: false,
  leaving: "",
  working: "",
  /** Whether to take the app off this computer is asked. */
  removing: false,
  busy: "",
  trouble: "",
  /** What `trouble` is about; null until the page is drawn with it. */
  about: null as string | null,
};

async function run(name: string, args?: Record<string, unknown>, busy = name) {
  mine.busy = busy;
  mine.trouble = "";
  await draw();
  try {
    await invoke(name, args);
  } catch (e) {
    mine.trouble = typeof e === "string" ? e : "unknown";
    mine.about = null;
  }
  mine.busy = "";
  await draw();
}

async function draw() {
  const look = await invoke<Look>("look");
  if (mine.about !== null && mine.about !== about(look)) mine.trouble = "";
  mine.about = about(look);
  // A link that was pasted there has done its work.
  if (look.offered && mine.address.trim().startsWith("bragnan:")) mine.address = "";
  mine.address ||= look.closed ?? "";
  if (look.rights_of) mine.working = look.rights_of;
  if (look.leaving) mine.removing = true;
  const t = (path: string, values?: Record<string, string>) => say(look.texts, path, values);
  document.documentElement.lang = look.locale;
  document.documentElement.dir = look.locale === "ar" ? "rtl" : "ltr";

  const button = (label: string, onclick: () => void, kind = "", busy = "") =>
    make("button", {
      type: "button",
      class: kind,
      textContent: label,
      disabled: mine.busy !== "",
      ariaBusy: String(busy !== "" && mine.busy === busy),
      onclick,
    });
  const trouble = mine.trouble || look.trouble;
  const unopened = look.waiting?.page ?? look.here.page;
  const shown =
    trouble !== null &&
    trouble !== "" &&
    make(
      "div",
      { class: "alert", role: "alert" },
      make("p", {}, t(`errors.${trouble}`)),
      trouble === "browser" && unopened !== null && make("code", {}, unopened),
    );
  // An update that failed says so where it was asked for, not among the instances.
  const ofUpdate = look.newer !== null && (trouble ?? "").startsWith("update");
  // Until the Bragnan of this computer is ready, nothing else is asked: another address would only confuse.
  const first = beingMade(look.here.now) && look.instances.length === 0 && !look.offered && !look.waiting;
  const ofHere = first || (trouble ?? "").startsWith("here");
  const alert = !ofUpdate && !ofHere && shown;

  const form = (label: string, help: string, value: "address" | "code", submit: string, command: string) => {
    const input = make("input", {
      id: value,
      value: mine[value],
      autocomplete: "off",
      spellcheck: false,
      required: true,
      disabled: mine.busy !== "",
      oninput: () => (mine[value] = input.value),
    });
    if (help) input.setAttribute("aria-describedby", `${value}-help`);
    return make(
      "form",
      {
        onsubmit: (e) => {
          e.preventDefault();
          void run(command, { [value]: mine[value] });
        },
      },
      make("label", { htmlFor: value }, label),
      input,
      help !== "" && make("small", { id: `${value}-help` }, help),
      make("button", {
        class: "main",
        textContent: submit,
        disabled: mine.busy !== "",
        ariaBusy: String(mine.busy === command),
      }),
    );
  };

  const connecting = () => {
    if (look.offered)
      return make(
        "section",
        {},
        make("p", {}, t("home.offered", { host: look.offered.host })),
        look.offered.fingerprint !== null && make("p", { class: "careful" }, t("home.offeredCareful")),
        look.offered.fingerprint !== null && make("code", {}, look.offered.fingerprint),
        alert,
        button(t("home.accept", { host: look.offered.host }), () => void run("accept"), "main", "accept"),
        button(t("home.cancel"), () => void run("cancel")),
      );
    if (look.waiting)
      return make(
        "section",
        {},
        make("p", { role: "status" }, t("home.waiting", { host: look.waiting.host })),
        alert,
        form(t("home.code"), "", "code", t("home.useCode"), "use_code"),
        button(t("home.again"), () => void run("connect", { address: look.waiting?.address }), "", "connect"),
        button(t("home.cancel"), () => void run("cancel")),
      );
    return make(
      "section",
      {},
      make("p", {}, t("home.intro")),
      alert,
      form(t("home.address"), t("home.addressHelp"), "address", t("home.connect"), "connect"),
      look.instances.length > 0 && button(t("home.cancel"), () => ((mine.another = false), void draw())),
    );
  };

  /** Connected, and nothing else yet: said here, where nobody has to look for it. */
  const fresh = (id: string, host: string) =>
    make(
      "section",
      {},
      make("h2", { role: "status" }, t("fresh.connected", { host })),
      make("p", {}, t("fresh.ask")),
      make("small", {}, t("fresh.what")),
      alert,
      button(
        t("fresh.yes"),
        () =>
          void run("work_on", { id }).then(() => {
            if (mine.trouble) return;
            mine.working = id;
            return draw();
          }),
        "main",
        "work_on",
      ),
      button(t("fresh.later"), () => void run("open", { id }), "", "open"),
      make("small", {}, t("fresh.where")),
    );

  const yours = () =>
    make(
      "section",
      {},
      alert,
      make(
        "ul",
        { ariaLabel: t("home.yours") },
        ...look.instances.map(({ id, host, own }) =>
          mine.leaving === id
            ? make(
                "li",
                { class: "sure" },
                make("p", {}, t(own ? "home.disconnectOwn" : "home.disconnectSure", { host })),
                button(t("home.cancel"), () => ((mine.leaving = ""), void draw())),
                button(t("home.disconnect"), () => void run("forget", { id }), "danger", "forget"),
              )
            : make(
                "li",
                {},
                make("b", {}, host),
                button(t("home.disconnect"), () => ((mine.leaving = id), void draw()), "quiet"),
                button(t("work.open"), () => ((mine.working = id), void draw())),
                button(t("home.open"), () => void run("open", { id }, `open ${id}`), "main", `open ${id}`),
              ),
        ),
      ),
      button(t("home.another"), () => ((mine.another = true), void draw())),
    );

  const set = (name: string, value: unknown) => void run("set_option", { name, value });
  const toggle = (name: "notifications" | "autostart" | "keep", on: boolean) =>
    make(
      "label",
      { class: "option" },
      make("input", {
        type: "checkbox",
        id: name,
        checked: on,
        onchange: (e) => set(name, (e.target as HTMLInputElement).checked),
      }),
      make("span", {}, t(`options.${name}`), make("small", {}, t(`options.${name}Help`))),
    );
  const keys = (name: "shortcut" | "dictation" | "ask", at: 0 | 1 | 2, help: string) =>
    make(
      "div",
      { class: "field" },
      make("label", { htmlFor: name }, t(`options.${name}`)),
      make(
        "select",
        { id: name, onchange: (e) => set(name, (e.target as HTMLSelectElement).value) },
        ...["", ...look.keys[at].all].map((k) =>
          make("option", {
            value: k,
            selected: k === (look.options[name] ?? ""),
            textContent: k ? keysOf(k, mac) : t("options.shortcutOff"),
          }),
        ),
      ),
      make("small", {}, t(shortcutNote(look.keys[at].state, help))),
    );
  const options = () =>
    make(
      "section",
      { class: "options" },
      make("h2", {}, t("options.title")),
      toggle("notifications", look.options.notifications),
      toggle("autostart", look.autostart),
      toggle("keep", look.options.keep),
      keys("shortcut", 0, "options.shortcutHelp"),
      keys("dictation", 1, look.types ? "options.dictationHelp" : "options.dictationCopies"),
      look.types
        ? keys("ask", 2, "options.askHelp")
        : make(
            "div",
            { class: "field" },
            make("label", { htmlFor: "ask" }, t("options.ask")),
            make("select", { id: "ask", disabled: true }, make("option", {}, t("options.shortcutOff"))),
            make("small", {}, t("options.askMissing")),
          ),
    );

  const its = { look, t, button, run, again: () => void draw(), alert: ofHere && shown };
  if (here.installing() && look.here.now.is === "none") {
    page.replaceChildren(here.before(its));
    return;
  }

  if (mine.removing) {
    const doing = mine.busy === "uninstall";
    page.replaceChildren(
      make(
        "section",
        {},
        make("h1", {}, t("uninstall.title")),
        make("p", {}, t("uninstall.what")),
        make("p", {}, t("uninstall.stays")),
        look.here.now.is !== "none" && make("p", { class: "careful" }, t("here.uninstall")),
        make("small", {}, t(`uninstall.how.${look.leaves.way}`, { path: look.leaves.path ?? "" })),
        // What was said before the question is not about it.
        mine.trouble.startsWith("uninstall") && shown,
        doing && make("p", { role: "status" }, t("uninstall.doing")),
        button(t("home.cancel"), () => ((mine.removing = false), (mine.trouble = ""), void draw()), "main"),
        button(t("uninstall.yes"), () => void run("uninstall"), "danger", "uninstall"),
      ),
    );
    return;
  }

  if (look.instances.every(({ id }) => id !== mine.working) || look.offered || look.waiting)
    mine.working = "";
  if (mine.working) {
    const back = () => ((mine.working = ""), (mine.trouble = ""), void draw());
    page.replaceChildren(
      ...(await work({ id: mine.working, trouble: mine.trouble, busy: mine.busy, t, button, run, back })),
    );
    return;
  }

  const typing = document.activeElement?.id;
  const caret =
    document.activeElement instanceof HTMLInputElement ? document.activeElement.selectionStart : null;
  const ask = look.offered || look.waiting || mine.another || look.instances.length === 0;
  const justNow = ask ? undefined : look.instances.find(({ id }) => id === look.fresh);
  page.replaceChildren(
    make(
      "header",
      {},
      make("img", { src: "/logo.png", alt: "", width: 40, height: 40 }),
      make("h1", {}, t("home.title")),
    ),
    look.newer !== null
      ? make(
          "section",
          {},
          make(
            "p",
            { role: "status" },
            t(mine.busy === "update_now" ? "options.updating" : "options.newer", { version: look.newer }),
          ),
          make("small", {}, t("options.updateHelp")),
          ofUpdate && shown,
          button(t("options.updateNow"), () => void run("update_now"), "main", "update_now"),
          button(t("options.update"), () => void run("update")),
        )
      : "",
    here.state(its) ?? "",
    first ? "" : ask ? connecting() : justNow ? fresh(justNow.id, justNow.host) : yours(),
    ask && !look.offered && !look.waiting && look.here.now.is === "none" ? here.offer(its) : "",
    first || justNow ? "" : options(),
    make(
      "footer",
      { class: "ways" },
      make("span", {}, t("options.version", { version: look.version })),
      button(t("uninstall.open"), () => ((mine.removing = true), (mine.trouble = ""), void draw()), "quiet"),
    ),
  );
  // Drawn again under the person's fingers: they go on where they were.
  const back = typing ? document.getElementById(typing) : null;
  if (back) {
    back.focus();
    if (back instanceof HTMLInputElement && back.type === "text" && caret !== null)
      back.setSelectionRange(caret, caret);
  } else if (ask && !first && !look.waiting) document.getElementById("address")?.focus();
}

// Connected: the form is empty for the next one.
void listen("changed", () => {
  if (mine.busy === "") mine.another = false;
  void draw();
});
void draw();
