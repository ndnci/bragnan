/**
 * A formula in plain characters (`\frac{a}{b^2}` → `a/b²`), for where it cannot be drawn: the
 * phone, whose screens have no MathML. What is not known keeps its name, so nothing is lost.
 */
const pairs = (list: string) =>
  Object.fromEntries(list.split(/\s+/).map((pair) => pair.split("=") as [string, string]));

const NAMES: Record<string, string> = {
  ...pairs(
    "alpha=α beta=β gamma=γ delta=δ epsilon=ε varepsilon=ε zeta=ζ eta=η theta=θ iota=ι kappa=κ lambda=λ mu=μ nu=ν xi=ξ pi=π rho=ρ sigma=σ tau=τ upsilon=υ phi=φ varphi=φ chi=χ psi=ψ omega=ω",
  ),
  ...pairs("Gamma=Γ Delta=Δ Theta=Θ Lambda=Λ Xi=Ξ Pi=Π Sigma=Σ Phi=Φ Psi=Ψ Omega=Ω hbar=ℏ ell=ℓ"),
  ...pairs(
    "times=× cdot=· div=÷ pm=± mp=∓ le=≤ leq=≤ ge=≥ geq=≥ ne=≠ neq=≠ approx=≈ equiv=≡ sim=∼ propto=∝ infty=∞ circ=∘ degree=° prime=′",
  ),
  ...pairs("sum=∑ prod=∏ int=∫ oint=∮ partial=∂ nabla=∇ ldots=… cdots=⋯ dots=…"),
  ...pairs("to=→ rightarrow=→ leftarrow=← Rightarrow=⇒ Leftrightarrow=⇔ implies=⇒ iff=⇔ mapsto=↦"),
  ...pairs("in=∈ notin=∉ subset=⊂ subseteq=⊆ cup=∪ cap=∩ emptyset=∅ forall=∀ exists=∃ neg=¬ land=∧ lor=∨"),
  ...pairs("angle=∠ perp=⊥ parallel=∥ mid=| langle=⟨ rangle=⟩ lfloor=⌊ rfloor=⌋ lceil=⌈ rceil=⌉"),
  quad: " ",
  qquad: " ",
  left: "",
  right: "",
  displaystyle: "",
  limits: "",
};
const SETS = pairs("R=ℝ N=ℕ Z=ℤ Q=ℚ C=ℂ E=𝔼 P=ℙ");
const PLAIN = "0123456789+-=()ni";
const UP = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ";
const DOWN = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₙᵢ";
/** Commands that only change how their argument looks. */
const LOOKS =
  /^(text|mathrm|mathbf|mathit|mathsf|mathcal|boldsymbol|operatorname|vec|hat|bar|overline|tilde)$/;

const long = (text: string) => [...text].length > 1;

export function readableMath(tex: string): string {
  let i = 0;

  const grouped = (text: string) => (long(text) && /[\s+\-−±=/,]/.test(text) ? `(${text})` : text);

  /** What a command or a mark applies to: a group, a command or one character. */
  const argument = (): string => {
    while (tex[i] === " ") i++;
    if (tex[i] === "{") {
      i++;
      return read("}");
    }
    if (tex[i] === "\\") return command();
    return tex[i++] ?? "";
  };

  const script = (mark: string, small: string): string => {
    const text = argument();
    const letters = [...text].map((c) => small[PLAIN.indexOf(c)]);
    if (letters.every(Boolean)) return letters.join("");
    if (text === "′") return text;
    return `${mark}${long(text) ? `(${text})` : text}`;
  };

  const command = (): string => {
    i++;
    const name = /^[A-Za-z]+/.exec(tex.slice(i))?.[0];
    if (!name) {
      const c = tex[i++] ?? "";
      return c === "\\" ? "\n" : /[,;:! ]/.test(c) ? " " : c;
    }
    i += name.length;
    if (/^[dt]?frac$/.test(name)) {
      const top = grouped(argument());
      return `${top}/${grouped(argument())}`;
    }
    if (name === "sqrt") {
      let root = "";
      if (tex[i] === "[") {
        i++;
        root = [...read("]")].map((c) => UP[PLAIN.indexOf(c)] ?? c).join("");
      }
      const of = argument();
      return `${root}√${long(of) ? `(${of})` : of}`;
    }
    if (name === "mathbb") {
      const letter = argument();
      return SETS[letter] ?? letter;
    }
    if (name === "begin" || name === "end") {
      argument();
      return "";
    }
    if (LOOKS.test(name)) return argument();
    return NAMES[name] ?? name;
  };

  const read = (end?: string): string => {
    let out = "";
    while (i < tex.length) {
      const c = tex[i]!;
      if (c === "\\") {
        out += command();
        continue;
      }
      i++;
      if (c === end) break;
      if (c === "{") out += read("}");
      else if (c === "^") out += script("^", UP);
      else if (c === "_") out += script("_", DOWN);
      // A stray brace is no word, and `&` only lines columns up.
      else if (c !== "}") out += c === "&" ? " " : c;
    }
    return out;
  };

  return read()
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .filter(Boolean)
    .join("\n");
}
