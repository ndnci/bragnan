import { describe, expect, it } from "vitest";
import { readableMath } from "./math";

describe("a formula in plain characters", () => {
  it.each([
    ["E = mc^2", "E = mc²"],
    ["\\frac{a+b}{2}", "(a+b)/2"],
    ["\\sqrt{x^2 + y^2}", "√(x² + y²)"],
    ["\\sqrt[3]{8} = 2", "³√8 = 2"],
    ["x_{10}^{n+1}", "x₁₀ⁿ⁺¹"],
    ["e^{i\\pi} + 1 = 0", "e^(iπ) + 1 = 0"],
    ["\\sum_{i=1}^{n} i \\le \\infty", "∑ᵢ₌₁ⁿ i ≤ ∞"],
    ["x \\in \\mathbb{R}, \\text{if } x \\neq 0", "x ∈ ℝ, if x ≠ 0"],
    ["\\begin{aligned} a &= 1 \\\\ b &= 2 \\end{aligned}", "a = 1\nb = 2"],
    ["\\unknown{ x}", "unknown x"],
  ])("%s", (tex, shown) => expect(readableMath(tex)).toBe(shown));

  it("ends on anything, even half written", () => {
    for (const tex of ["\\", "^", "\\frac{", "\\sqrt[", "}}", "_{", "\\frac", "{".repeat(200)])
      expect(typeof readableMath(tex)).toBe("string");
  });
});
