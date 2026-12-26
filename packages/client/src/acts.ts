// What was done with the mouse or the keyboard of a computer, as the server and the computer write it down
// (crates/computer/src/order.rs, `Act::line`; pages.rs, `PageAct::line` for a page of a browser), read again to be
// said in the person's language.

export type Act =
  | { kind: "press" | "click" | "fill"; name: string }
  | { kind: "choose"; name: string; choice: string }
  | { kind: "type" | "back" }
  | { kind: "keys"; keys: string }
  | { kind: "down" | "up" };

/** Rust writes a name between quotes, with these before what would end it. */
const plain = (name: string) => name.replace(/\\(["\\'])/g, "$1");

/** `null` for a line that says something else: it is shown as it is. */
export function actOf(line: string): Act | null {
  let m = /^press "(.*)"$/s.exec(line);
  if (m) return { kind: "press", name: plain(m[1]!) };
  m = /^click "(.*)" at -?\d+,-?\d+$/s.exec(line);
  if (m) return { kind: "click", name: plain(m[1]!) };
  m = /^write \d+ characters in "(.*)"(?:, then Enter)?$/s.exec(line);
  if (m) return { kind: "fill", name: plain(m[1]!) };
  // Neither a choice nor a name can hold a quote that is not marked.
  m = /^choose "((?:[^"\\]|\\.)*)" in "(.*)"$/s.exec(line);
  if (m) return { kind: "choose", choice: plain(m[1]!), name: plain(m[2]!) };
  if (/^write \d+ characters$/.test(line)) return { kind: "type" };
  if (line === "go back") return { kind: "back" };
  m = /^keys (.+)$/.exec(line);
  if (m) return { kind: "keys", keys: m[1]! };
  m = /^scroll (down|up)$/.exec(line);
  return m && { kind: m[1] as "down" | "up" };
}

/** What was done in a browser: its site, then the rest of the line. A site holds no space after its colon. */
export function inSite(about: string): { site: string; rest: string } {
  const at = about.indexOf(": ");
  return at < 0 ? { site: about, rest: "" } : { site: about.slice(0, at), rest: about.slice(at + 2) };
}
