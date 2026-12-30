import { expect, test } from "vitest";
import { kindOf } from "./Terminal";

test("a line of the installer has the colour of its mark", () => {
  const kinds = {
    "  ✓ Docker 29.10.2": "ok",
    "  ! 2906 MB of memory: enough to start": "warn",
    "  ✗ Docker does not answer": "bad",
    "error: nothing was changed: Docker does not answer": "bad",
    "==> Backing up (before the update)": "part",
    "  · compose.yml changed": undefined,
    "What an ordinary program says! An error: none.": undefined,
    "": undefined,
  };
  for (const [line, kind] of Object.entries(kinds)) expect(kindOf(line), line).toBe(kind);
});
