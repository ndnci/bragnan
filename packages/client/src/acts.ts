// What was done with the mouse or the keyboard of a computer, as the server and the computer write it down
// (crates/computer/src/order.rs, `Act::line`), read again to be said in the person's language.

export type Act =
  | { kind: "press" | "click" | "fill"; name: string }
  | { kind: "type" }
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
  m = /^write \d+ characters in "(.*)"$/s.exec(line);
  if (m) return { kind: "fill", name: plain(m[1]!) };
  if (/^write \d+ characters$/.test(line)) return { kind: "type" };
  m = /^keys (.+)$/.exec(line);
  if (m) return { kind: "keys", keys: m[1]! };
  m = /^scroll (down|up)$/.exec(line);
  return m && { kind: m[1] as "down" | "up" };
}
