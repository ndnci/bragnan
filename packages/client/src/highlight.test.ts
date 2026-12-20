import { describe, expect, it } from "vitest";
import { highlight } from "./highlight";

describe("coloured code", () => {
  it("says what each piece is and loses none of the text", () => {
    const code = 'const a = "b"; // c\n';
    const tokens = highlight(code, "JS")!;
    expect(tokens.map((t) => t.text).join("")).toBe(code);
    expect(tokens).toContainEqual({ text: "const", scope: "keyword" });
    expect(tokens).toContainEqual({ text: '"b"', scope: "string" });
    expect(tokens).toContainEqual({ text: "// c", scope: "comment" });
  });

  it("leaves a language it does not know, and very long code, as they are", () => {
    expect(highlight("a", "")).toBeNull();
    expect(highlight("a", "klingon")).toBeNull();
    expect(highlight("a".repeat(60_001), "js")).toBeNull();
  });
});
