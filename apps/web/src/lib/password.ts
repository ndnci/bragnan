const LOWER = "abcdefghijkmnopqrstuvwxyz";
const UPPER = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS = "23456789";
const SYMBOLS = "!#$%&*+-=?@_";

/** A uniformly random index below `n`, from the platform's CSPRNG (no modulo bias). */
function randomBelow(n: number, random: (buf: Uint32Array) => Uint32Array): number {
  const limit = Math.floor(0x1_0000_0000 / n) * n;
  const buf = new Uint32Array(1);
  for (;;) {
    const v = random(buf)[0] ?? 0;
    if (v < limit) return v % n;
  }
}

/**
 * A random password of `length` characters with at least one lowercase letter, uppercase letter,
 * digit and (when `symbols`) symbol. Look-alike characters (l, I, O, 0, 1) are left out.
 */
export function generatePassword(
  length = 20,
  symbols = true,
  random: (buf: Uint32Array) => Uint32Array = (b) => crypto.getRandomValues(b),
): string {
  const sets = symbols ? [LOWER, UPPER, DIGITS, SYMBOLS] : [LOWER, UPPER, DIGITS];
  const size = Math.max(length, sets.length);
  const all = sets.join("");
  const chars = sets.map((s) => s[randomBelow(s.length, random)] ?? "");
  while (chars.length < size) chars.push(all[randomBelow(all.length, random)] ?? "");
  // Fisher–Yates so the guaranteed characters are not always first.
  for (let i = chars.length - 1; i > 0; i--) {
    const j = randomBelow(i + 1, random);
    [chars[i], chars[j]] = [chars[j] ?? "", chars[i] ?? ""];
  }
  return chars.join("");
}
