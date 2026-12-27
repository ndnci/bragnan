// @ts-check
// Joining a call as a guest, by its link (ADR-0222): what the page of each service shows is read as somebody would
// read it, and one thing is done at a time: write the name, ask to join, wait to be let in. The rules know the
// English pages, which is the language a call is opened in. Nothing here goes around what a service asks of a
// guest: when it wants an account or refuses, the call is not joined and the person is told.

/**
 * What a page shows: its address, its words, its buttons and its fields that can be used.
 * @typedef {{ url: string, text: string, buttons: string[], fields: string[] }} Seen
 * @typedef {"coming" | "waiting" | "in" | "over"} Phase
 * @typedef {{ click: RegExp } | { fill: RegExp, with: "name" | "password" }} Act
 * @typedef {{ button?: RegExp, field?: RegExp, with?: "name" | "password", inside?: boolean }} Way
 * @typedef {{ over: RegExp[], refused: [RegExp, string][], waits: RegExp[], inside: RegExp, ways: Way[],
 *   chat?: { open: RegExp, field: RegExp } }} Rules
 */

/** @type {Record<string, Rules>} */
export const RULES = {
  jitsi: {
    over: [
      /You have been (kicked|removed)/i,
      /The (meeting|conference) has (been )?(ended|terminated)/i,
      /Thank you for using/i,
    ],
    refused: [
      [/The conference has not yet started|Waiting for an authenticated user|I am the host/i, "not_started"],
      [/(maximum|limit).{0,40}(participants|users).{0,20}reached/i, "full"],
      [/join request was rejected|request to join.{0,40}(denied|rejected)/i, "refused"],
    ],
    waits: [/Asking to join meeting|request to join.{0,30}(sent|pending)|Waiting for the host/i],
    inside: /^(Leave the meeting|Leave|Hang ?up)$/i,
    ways: [
      { button: /^(Continue in this browser|Launch in web|Join in browser)$/i },
      { field: /password/i, with: "password" },
      { field: /name/i, with: "name" },
      { button: /^(Join meeting|Ask to join|Join|OK)$/i },
    ],
  },
  meet: {
    over: [
      /You('ve| have) been removed from the (meeting|call)/i,
      /You('ve)? left the (meeting|call)/i,
      /(meeting|call) (has )?ended/i,
    ],
    refused: [
      [/You can't join this (video )?call|someone in the call denied|denied your request/i, "refused"],
      [/Check your meeting code|Invalid video call name/i, "no_such_call"],
      [/You're not allowed to join|must be signed in|Sign in to (join|continue)/i, "account"],
    ],
    waits: [
      /Asking to (be let in|join)/i,
      /when someone lets you in/i,
      /Please wait until a meeting host/i,
      /You'll join the (call|meeting)/i,
    ],
    inside: /^Leave call$/i,
    ways: [
      { button: /^(Continue without (microphone|camera|microphone and camera)|Got it|Dismiss|Not now)$/i },
      { field: /Your name/i, with: "name" },
      { button: /^(Ask to join|Join now|Join anyway)$/i },
    ],
    chat: { open: /^Chat with everyone$/i, field: /^Send a message/i },
  },
  zoom: {
    over: [
      /This meeting has been ended by (the )?host/i,
      /You have been removed/i,
      /(meeting|host) has (been )?ended/i,
    ],
    refused: [
      [/host has (removed|declined|denied)|not (been )?admitted/i, "refused"],
      [/(meeting ID|This meeting link) is (not valid|invalid)|Invalid meeting ID/i, "no_such_call"],
      [/sign in to join|requires? (authentication|you to sign in)|authorized attendees only/i, "account"],
      [/(Passcode|Password) (is )?(wrong|incorrect)|Incorrect passcode/i, "password"],
    ],
    waits: [
      /host will let you in soon/i,
      /We've let (them|the host) know you're here/i,
      /waiting for the host to start/i,
      /meeting has not started/i,
    ],
    inside: /^(Leave|Leave Meeting)$/i,
    ways: [
      { button: /^(Accept( all)?( cookies)?|I Agree|Got it|Continue without (mic|camera|audio|video).*)$/i },
      { button: /^Join from (your )?browser$/i },
      { field: /passcode|password|input-for-pwd/i, with: "password" },
      { field: /your name|input-for-name/i, with: "name" },
      { button: /^Join$/i },
      // Without it, a guest sees the call and hears nothing.
      { button: /^Join Audio by Computer$/i, inside: true },
    ],
    chat: { open: /^(open the chat panel|chat)$/i, field: /type message here/i },
  },
  teams: {
    over: [
      /You('ve| have) been removed from (this|the) (meeting|call)/i,
      /You left the (meeting|call)/i,
      /(meeting|call) (has )?ended/i,
    ],
    refused: [
      [/Your request to join was declined|you were denied|couldn't let you in/i, "refused"],
      [/sign in to (join|continue)|only people with an account/i, "account"],
      [/couldn't find (a|the) meeting|meeting (doesn't exist|isn't available)/i, "no_such_call"],
    ],
    waits: [/Someone will let you in/i, /let you in (shortly|soon)/i, /When the meeting starts/i],
    inside: /^(Leave( \(.*\))?|Hang up)$/i,
    ways: [
      { button: /^(Continue on this browser|Join on the web instead)$/i },
      { button: /^Continue without (audio|video).*$/i },
      { field: /(type|enter) your name|prejoin-display-name/i, with: "name" },
      { button: /^Join now$/i },
    ],
    chat: { open: /^(Chat|Show conversation).*$/i, field: /type a (new )?message/i },
  },
};

/**
 * Where a page is: what it says first, then its buttons.
 * @param {string} service @param {Seen} seen @returns {{ phase: Phase, why?: string }}
 */
export function phaseOf(service, seen) {
  const r = RULES[service];
  if (!r) throw new Error(`Unknown service: ${service}`);
  const inside = seen.buttons.some((b) => r.inside.test(b));
  const waits = r.waits.some((x) => x.test(seen.text));
  // Somebody in the call may write these words: only a page without the button to leave says them itself.
  if (!inside) {
    if (r.over.some((x) => x.test(seen.text))) return { phase: "over", why: "ended" };
    const no = r.refused.find(([x]) => x.test(seen.text));
    if (no) return { phase: "over", why: no[1] };
  }
  // A lobby has a button to leave too; somebody who is let in no longer reads these words but in the chat.
  if (waits && !(inside && seen.buttons.length > 6)) return { phase: "waiting" };
  return { phase: inside ? "in" : "coming" };
}

/**
 * What is to be done on a page that waits for somebody, or nothing. `done`: the fields that are filled in.
 * @param {string} service @param {Seen} seen @param {Set<string>} done @param {boolean} password
 * @param {boolean} inside @returns {Act | null}
 */
export function actOn(service, seen, done, password, inside = false) {
  for (const w of RULES[service]?.ways ?? []) {
    if (!!w.inside !== inside) continue;
    const { button, field } = w;
    if (field && w.with && !done.has(w.with) && (w.with === "name" || password)) {
      if (seen.fields.some((f) => field.test(f))) return { fill: field, with: w.with };
    }
    if (button && seen.buttons.some((b) => button.test(b))) return { click: button };
  }
  return null;
}

/**
 * The address a call is opened at, so that its page asks for as little as it can.
 * @param {string} service @param {string} link @param {string} name
 */
export function opened(service, link, name) {
  const url = new URL(link);
  if (service === "jitsi") {
    url.hash = [
      "config.prejoinConfig.enabled=false",
      "config.startWithAudioMuted=true",
      "config.startWithVideoMuted=true",
      "config.disableDeepLinking=true",
      "config.defaultLanguage=%22en%22",
      `userInfo.displayName=${encodeURIComponent(JSON.stringify(name))}`,
    ].join("&");
  }
  if (service === "meet") url.searchParams.set("hl", "en");
  if (service === "teams") {
    url.searchParams.set("msLaunch", "false");
    url.searchParams.set("suppressPrompt", "true");
    url.searchParams.set("directDl", "true");
    url.searchParams.set("lang", "en-us");
  }
  return url.href;
}

/** What a page shows, read in the page. @returns {Seen} */
function look() {
  /** @param {Element} e */
  const usable = (e) => {
    const b = e.getBoundingClientRect();
    if (!b.width || !b.height || getComputedStyle(e).visibility === "hidden") return false;
    return !(/** @type {HTMLButtonElement} */ (e).disabled) && e.getAttribute("aria-disabled") !== "true";
  };
  /** @param {Element} e */
  const said = (e) => {
    const words = e.getAttribute("aria-label") || /** @type {HTMLElement} */ (e).innerText || "";
    return (words.trim().split("\n")[0] ?? "").slice(0, 120);
  };
  return {
    url: location.href,
    text: (document.body?.innerText ?? "").slice(0, 6000),
    buttons: [...document.querySelectorAll('button, [role="button"], a[href]')]
      .filter(usable)
      .map(said)
      .filter(Boolean)
      .slice(0, 80),
    fields: [...document.querySelectorAll("input, textarea")]
      .filter(usable)
      .map((e) =>
        ["aria-label", "placeholder", "id", "data-tid", "type"].map((a) => e.getAttribute(a) ?? "").join(" "),
      )
      .slice(0, 20),
  };
}

/** Nobody was heard for this long, in seconds: the call is left. */
export const STILL = 15 * 60;
const LOOKS_EVERY = 1500;

/**
 * A call that is being joined, then attended.
 * @param {import("playwright-core").Page} page
 * @param {{ service: string, link: string, name: string, password?: string, hello?: string }} asked
 * @param {{ silence: number }} heard
 */
export function attend(page, asked, heard) {
  /** @type {{ phase: Phase, why?: string, says?: string }} */
  const now = { phase: "coming" };
  /** @type {Set<string>} */
  const done = new Set();
  let over = false;
  let greeted = false;

  /** @param {RegExp} name */
  const click = async (name) => {
    for (const f of page.frames()) {
      const b = f.getByRole("button", { name }).or(f.getByRole("link", { name })).first();
      if (await b.isVisible().catch(() => false)) return b.click({ timeout: 4000 });
    }
  };

  /** @param {RegExp} field @param {"name" | "password"} what */
  const fill = async (field, what) => {
    for (const f of page.frames()) {
      const fields = f.locator("input, textarea");
      const count = Math.min(await fields.count().catch(() => 0), 20);
      for (let i = 0; i < count; i++) {
        const e = fields.nth(i);
        const says = await e
          .evaluate((x) =>
            ["aria-label", "placeholder", "id", "data-tid", "type"]
              .map((a) => x.getAttribute(a) ?? "")
              .join(" "),
          )
          .catch(() => "");
        if (!field.test(says) || !(await e.isVisible().catch(() => false))) continue;
        await e.fill(what === "name" ? asked.name : (asked.password ?? ""), { timeout: 4000 });
        done.add(what);
        return;
      }
    }
  };

  /** Everybody there is told who came, and what for. */
  const greet = async () => {
    const hello = asked.hello;
    if (!hello || greeted) return;
    greeted = true;
    if (asked.service === "jitsi") {
      await page.evaluate((words) => {
        const c = /** @type {any} */ (window).APP?.conference;
        (c?._room ?? c?.room)?.sendTextMessage?.(words);
      }, hello);
      return;
    }
    const chat = RULES[asked.service]?.chat;
    if (!chat) return;
    await click(chat.open);
    for (const f of page.frames()) {
      const e = f.getByRole("textbox", { name: chat.field }).or(f.getByPlaceholder(chat.field)).first();
      const there = await e.waitFor({ state: "visible", timeout: 3000 }).then(
        () => true,
        () => false,
      );
      if (!there) continue;
      await e.fill(hello, { timeout: 4000 });
      await e.press("Enter");
      break;
    }
    await click(chat.open);
  };

  const see = async () => {
    /** @type {Seen} */
    const all = { url: page.url(), text: "", buttons: [], fields: [] };
    for (const f of page.frames().slice(0, 8)) {
      const s = await f.evaluate(look).catch(() => null);
      if (!s) continue;
      all.text += `${s.text}\n`;
      all.buttons.push(...s.buttons);
      all.fields.push(...s.fields);
    }
    return all;
  };

  const follow = async () => {
    while (!over) {
      const seen = await see();
      const { phase, why } = phaseOf(asked.service, seen);
      // What the page says, for whoever has to understand why a call was not joined.
      now.says = phase === "in" ? undefined : seen.text.replace(/\s+/g, " ").trim().slice(0, 300);
      if (phase === "over") {
        Object.assign(now, { phase, why });
        return;
      }
      if (now.phase === "in" && heard.silence > STILL) {
        Object.assign(now, { phase: "over", why: "quiet" });
        return;
      }
      // Once in, a page that changes for a moment (a window over it, a line that comes back) is still the call.
      if (now.phase !== "in") now.phase = phase;
      const act = actOn(asked.service, seen, done, !!asked.password, phase === "in");
      if (act) await ("click" in act ? click(act.click) : fill(act.fill, act.with)).catch(() => undefined);
      if (phase === "in") await greet().catch(() => undefined);
      await new Promise((r) => setTimeout(r, LOOKS_EVERY));
    }
  };

  const begun = page
    .goto(opened(asked.service, asked.link, asked.name), { timeout: 45_000, waitUntil: "domcontentloaded" })
    .then(follow)
    .catch((e) => {
      const says = String(/** @type {Error} */ (e)?.message ?? e)
        .split("\n")[0]
        ?.slice(0, 300);
      if (!over) Object.assign(now, { phase: "over", why: "unreachable", says });
    });

  return {
    now,
    async leave() {
      over = true;
      await begun;
      const r = RULES[asked.service];
      if (now.phase === "in" && r) await click(r.inside).catch(() => undefined);
      if (now.phase !== "over") Object.assign(now, { phase: "over", why: "left" });
      await page.close().catch(() => undefined);
    },
  };
}
