/**
 * The calculator of an answer: what `= price * people` is worth with the values somebody chose.
 * Arithmetic and a fixed list of functions, read by hand: nothing here is ever run as code, and
 * an answer cannot reach anything with it. `crates/views` reads the same language, checked on the
 * same examples (`contracts/answer-formulas.json`).
 */
export type Scope = Readonly<Record<string, number>>;

/** Longer than any sensible formula, short enough to be read at each move of a slider. */
const MAX_LENGTH = 500;
const MAX_DEPTH = 40;

const mod = (a: number, b: number) => a - b * Math.floor(a / b);
/** Half away from zero, as people round. */
const round = (x: number, digits = 0) => {
  const p = 10 ** Math.min(12, Math.max(0, Math.trunc(digits)));
  return (Math.sign(x) * Math.floor(Math.abs(x) * p + 0.5 + 1e-9)) / p;
};

/** Each with how many values it takes: least, most. */
const FUNCTIONS: Record<string, [number, number, (...x: number[]) => number]> = {
  min: [1, 20, Math.min],
  max: [1, 20, Math.max],
  sum: [1, 20, (...x) => x.reduce((a, b) => a + b, 0)],
  avg: [1, 20, (...x) => x.reduce((a, b) => a + b, 0) / x.length],
  round: [1, 2, round],
  floor: [1, 1, Math.floor],
  ceil: [1, 1, Math.ceil],
  abs: [1, 1, Math.abs],
  sqrt: [1, 1, Math.sqrt],
  pow: [2, 2, (a, b) => a ** b],
  mod: [2, 2, mod],
  exp: [1, 1, Math.exp],
  ln: [1, 1, Math.log],
  log: [1, 1, Math.log10],
  sin: [1, 1, Math.sin],
  cos: [1, 1, Math.cos],
  tan: [1, 1, Math.tan],
  if: [3, 3, (test, yes, no) => (test !== 0 ? yes : no)],
  // What is paid each period for a loan: its rate per period, how many periods, the amount.
  pmt: [3, 3, (rate, n, amount) => (rate === 0 ? amount / n : (amount * rate) / (1 - (1 + rate) ** -n))],
};
const CONSTANTS: Scope = { pi: Math.PI, e: Math.E };

const RANKS: Record<string, (a: number, b: number) => number>[] = [
  { "||": (a, b) => +(a !== 0 || b !== 0) },
  { "&&": (a, b) => +(a !== 0 && b !== 0) },
  {
    "<": (a, b) => +(a < b),
    "<=": (a, b) => +(a <= b),
    ">": (a, b) => +(a > b),
    ">=": (a, b) => +(a >= b),
    "==": (a, b) => +(a === b),
    "!=": (a, b) => +(a !== b),
  },
  { "+": (a, b) => a + b, "-": (a, b) => a - b },
  { "*": (a, b) => a * b, "/": (a, b) => a / b, "%": mod },
];

const TOKEN =
  /\s*(?:(\d+\.?\d*(?:[eE][+-]?\d+)?|\.\d+)|([A-Za-z_]\w*)|(<=|>=|==|!=|&&|\|\||[-+*/^%()<>,?:])|(\S))/g;

export class FormulaError extends Error {}

export type Formula = (scope: Scope) => number;

/** A formula ready to be computed with any values; throws a `FormulaError` when it cannot be read. */
export function compile(source: string): Formula {
  const text = source.trim().replace(/^=/, "");
  if (text.length > MAX_LENGTH) throw new FormulaError("The formula is too long.");
  const tokens = [...text.matchAll(TOKEN)];
  let at = 0;
  let depth = 0;
  const eat = (mark: string) => {
    if (tokens[at]?.[3] !== mark) return false;
    at++;
    return true;
  };
  const want = (mark: string) => {
    if (!eat(mark)) throw new FormulaError(`“${mark}” is missing.`);
  };
  const deeper = (read: () => Formula): Formula => {
    if (++depth > MAX_DEPTH) throw new FormulaError("The formula is too deep.");
    const formula = read();
    depth--;
    return formula;
  };

  const choice = (): Formula =>
    deeper(() => {
      const test = ranked(0);
      if (!eat("?")) return test;
      const yes = choice();
      want(":");
      const no = choice();
      // Both are computed: a name nobody knows is a mistake wherever it is.
      return (s) => {
        const [asked, a, b] = [test(s), yes(s), no(s)];
        return asked !== 0 ? a : b;
      };
    });

  /** Operators of one rank, from left to right. */
  const ranked = (rank: number): Formula => {
    const marks = RANKS[rank];
    if (!marks) return signed();
    let left = ranked(rank + 1);
    for (;;) {
      const mark = tokens[at]?.[3];
      if (mark === undefined || !Object.hasOwn(marks, mark)) return left;
      at++;
      const [a, b, apply] = [left, ranked(rank + 1), marks[mark]!];
      left = (s) => apply(a(s), b(s));
    }
  };

  const signed = (): Formula => {
    if (eat("-")) {
      const of = deeper(signed);
      return (s) => -of(s);
    }
    if (eat("+")) return deeper(signed);
    const base = value();
    if (!eat("^")) return base;
    const by = deeper(signed);
    return (s) => base(s) ** by(s);
  };

  const value = (): Formula => {
    const token = tokens[at++];
    if (!token) throw new FormulaError("The formula stops too early.");
    const [, number, name, mark] = token;
    if (number !== undefined) {
      const n = Number(number);
      return () => n;
    }
    if (mark === "(") {
      const inside = choice();
      want(")");
      return inside;
    }
    if (name === undefined) throw new FormulaError(`“${token[0].trim()}” is not expected here.`);
    if (!eat("("))
      return (s) => {
        if (Object.hasOwn(s, name)) return s[name]!;
        if (Object.hasOwn(CONSTANTS, name)) return CONSTANTS[name]!;
        throw new FormulaError(`Nothing is called “${name}”.`);
      };
    if (!Object.hasOwn(FUNCTIONS, name)) throw new FormulaError(`There is no function “${name}”.`);
    const given: Formula[] = [];
    if (!eat(")")) {
      do given.push(choice());
      while (eat(","));
      want(")");
    }
    const [least, most, apply] = FUNCTIONS[name]!;
    if (given.length < least || given.length > most)
      throw new FormulaError(`“${name}” does not take ${given.length} values.`);
    return (s) => apply(...given.map((g) => g(s)));
  };

  const whole = choice();
  if (at < tokens.length) throw new FormulaError(`“${tokens[at]![0].trim()}” is not expected here.`);
  return whole;
}

/** What a value of an answer is worth: a number as it is, a formula with these values, else null. */
export function valueOf(value: unknown, scope: Scope): number | null {
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value !== "string" || value.trim() === "") return null;
  try {
    const n = compile(value)(scope);
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}
