import { ApiError } from "@bragnan/sdk";
import { describe, expect, it } from "vitest";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { errorMessage, fieldErrors, saidHere, shouldRetry, unsaid } from "./errors";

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

  it("a refusal by the role names what it does not allow", () => {
    const t = (key: string, values?: Record<string, string | number>) =>
      values ? `${key} ${Object.values(values).join()}` : key;
    const refused = (code: string) =>
      new ApiError(403, { code: "forbidden", fields: [{ field: "role", code }] } as never);
    const said = "roles.refused roles.capabilities.code.name";
    expect(errorMessage(refused("code"), t)).toBe(said);
    expect(fieldErrors(refused("code"), t)).toEqual({ role: said });
    expect(errorMessage(refused("from_the_future"), t)).toBe("errors.forbidden");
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

  it("what no field on screen said is left to say, once", () => {
    const t = Object.assign((key: string) => key, { has: () => true });
    const refusal = () =>
      new ApiError(422, {
        code: "validation_failed",
        fields: [
          { field: "base_url", code: "invalid" },
          { field: "api_key", code: "key_needed" },
        ],
      } as never);
    const [silent, half, whole, own] = [refusal(), refusal(), refusal(), refusal()];
    expect(unsaid(silent, t)).toBe("errors.fields.invalid errors.fields.key_needed");
    // The form has a field for the address, and none for the key. Counting the messages shows none of them.
    const errs = fieldErrors(half, t);
    expect(Object.keys(errs)).toHaveLength(2);
    expect(errs.base_url).toBe("errors.fields.invalid");
    expect(unsaid(half, t)).toBe("errors.fields.key_needed");
    errorMessage(whole, t);
    expect(unsaid(whole, t)).toBeNull();
    saidHere(own);
    expect(unsaid(own, t)).toBeNull();
    // An error that is about no field.
    const lost = new ApiError(500, undefined);
    expect(unsaid(lost, t)).toBe("errors.generic");
    expect(unsaid(lost, t)).toBeNull();
  });

  it("a file refused by a proxy in front, with a page of its own, is still too large", () => {
    const t = Object.assign((key: string) => key, { has: () => true });
    expect(errorMessage(new ApiError(413, undefined), t)).toBe("errors.payload_too_large");
    expect(errorMessage(new ApiError(502, undefined), t)).toBe("errors.generic");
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

describe("shouldRetry", () => {
  const failed = (status: number) => new ApiError(status, { code: "x" });
  it("asks again after a network failure or a server error, three times at most", () => {
    expect(shouldRetry(0, new TypeError("fetch failed"))).toBe(true);
    expect(shouldRetry(1, failed(502))).toBe(true);
    expect(shouldRetry(3, failed(502))).toBe(false);
  });
  it("never asks again what the server refused, but a timeout or a rate limit", () => {
    expect(shouldRetry(0, failed(404))).toBe(false);
    expect(shouldRetry(0, failed(403))).toBe(false);
    expect(shouldRetry(0, failed(408))).toBe(true);
    expect(shouldRetry(0, failed(429))).toBe(true);
  });
});
