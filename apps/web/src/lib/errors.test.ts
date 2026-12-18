import { ApiError } from "@bragnan/sdk";
import { describe, expect, it } from "vitest";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { errorMessage, fieldErrors } from "./errors";

const root = join(__dirname, "../../../..");
const messages = JSON.parse(readFileSync(join(root, "packages/i18n/messages/en.json"), "utf8")) as {
  errors: { fields: Record<string, string> };
};

/** Field codes written in the server's sources: at the error itself, or in the crates' own failures. */
function serverCodes(): Map<string, string> {
  const found = new Map<string, string>();
  const patterns = [
    /Error::field\(\s*(?:"[^"]*"|[\w.]+|&?format!\([^)]*\))\s*,\s*"(\w+)"/g,
    /\bfe\(\s*(?:"[^"]*"|[\w.]+|&?format!\([^)]*\))\s*,\s*"(\w+)"/g,
    /\bfail\(\s*"(\w+)"\s*\)/g,
    /Failure::\w+(?:\(_\))? => "(\w+)",/g,
  ];
  for (const crate of readdirSync(join(root, "crates"))) {
    for (const file of readdirSync(join(root, "crates", crate, "src"), {
      recursive: true,
      encoding: "utf8",
    })) {
      if (!file.endsWith(".rs")) continue;
      const source = readFileSync(join(root, "crates", crate, "src", file), "utf8").split("#[cfg(test)]")[0]!;
      for (const p of patterns) for (const m of source.matchAll(p)) found.set(m[1]!, `${crate}/src/${file}`);
    }
  }
  return found;
}

describe("field errors", () => {
  it("every code the server sends has a message", () => {
    const codes = serverCodes();
    expect(codes.size).toBeGreaterThan(60);
    const missing = [...codes].filter(([code]) => !(code in messages.errors.fields));
    expect(missing.map(([code, file]) => `${code} (${file})`)).toEqual([]);
  });

  it("an unknown code still says the value is wrong", () => {
    const t = Object.assign((key: string) => key, { has: (key: string) => key === "errors.fields.required" });
    const error = new ApiError(422, {
      code: "validation_failed",
      fields: [
        { field: "a", code: "required" },
        { field: "b", code: "from_the_future" },
      ],
    } as never);
    expect(fieldErrors(error, t)).toEqual({ a: "errors.fields.required", b: "errors.fields.invalid" });
  });

  it("a refused model choice says why, and that a kept one was removed", () => {
    const t = Object.assign((key: string) => key, { has: () => true });
    const refused = (field: string, code: string) =>
      new ApiError(403, { code: "forbidden", fields: [{ field, code }] } as never);
    expect(errorMessage(refused("model", "model_not_allowed"), t)).toBe("errors.fields.model_not_allowed");
    expect(errorMessage(refused("kept_model", "model_unavailable"), t)).toBe(
      "errors.fields.kept_model_cleared",
    );
    for (const code of ["model_choice_off", "model_not_allowed", "model_unavailable", "model_unknown"])
      expect(code in messages.errors.fields).toBe(true);
    expect("kept_model_cleared" in messages.errors.fields).toBe(true);
  });
});
