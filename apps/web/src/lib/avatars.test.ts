// Sample names in other languages, on purpose. cspell:ignore élodie Ørsted
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  DRAWN,
  MAX_PICTURE_BYTES,
  drawnSrc,
  initials,
  isDrawn,
  pictureProblem,
  showsInitials,
} from "./avatars";

const repo = join(__dirname, "../../../..");

describe("avatars", () => {
  it("writes the initials of the first and last words", () => {
    expect(initials("Ada Lovelace")).toBe("AL");
    expect(initials("  ada  ")).toBe("A");
    expect(initials("Jean-Luc de la Fontaine")).toBe("JF");
    expect(initials("élodie Ørsted")).toBe("ÉØ");
    expect(initials("")).toBe("?");
    // A letter outside the basic plane stays whole.
    expect(initials("𝒜da")).toBe("𝒜");
  });

  it("shows initials to those who have neither a picture nor a drawn avatar", () => {
    expect(showsInitials(null)).toBe(true);
    expect(showsInitials({})).toBe(true);
    expect(showsInitials({ drawn: null, picture_url: null })).toBe(true);
    // An avatar that no longer exists is not drawn: the initials come back.
    expect(showsInitials({ drawn: "x1" })).toBe(true);
    expect(showsInitials({ drawn: "f1" })).toBe(false);
    expect(showsInitials({ picture_url: "/api/v1/avatars/1" })).toBe(false);
  });

  it("knows the drawn avatars by id, as the server does", () => {
    expect(isDrawn("f1")).toBe(true);
    expect(isDrawn("m5")).toBe(true);
    expect(isDrawn("x1")).toBe(false);
    expect(isDrawn(null)).toBe(false);
    expect(drawnSrc("f3")).toBe("/avatars/f3.svg");
    const rust = readFileSync(join(repo, "crates/identity/src/avatar.rs"), "utf8");
    const server = /pub const DRAWN: \[&str; \d+\] = \[([^\]]+)\]/.exec(rust)?.[1];
    expect(server?.match(/"([^"]+)"/g)?.map((s) => s.slice(1, -1))).toEqual([...DRAWN]);
  });

  it("ships every drawn avatar as a plain picture", () => {
    for (const id of DRAWN) {
      const svg = readFileSync(join(__dirname, "../../public/avatars", `${id}.svg`), "utf8");
      expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg"')).toBe(true);
      // Nothing that runs or loads: shapes and colours only.
      expect(svg).not.toMatch(/<script|on[a-z]+=|href|<image|<foreignObject/i);
    }
  });

  it("takes PNG, JPEG and WebP pictures of 10 MB at most", () => {
    expect(pictureProblem({ type: "image/png", size: 1000 })).toBeNull();
    expect(pictureProblem({ type: "image/webp", size: MAX_PICTURE_BYTES })).toBeNull();
    expect(pictureProblem({ type: "image/svg+xml", size: 1000 })).toBe("not_image");
    expect(pictureProblem({ type: "image/gif", size: 1000 })).toBe("not_image");
    expect(pictureProblem({ type: "image/jpeg", size: MAX_PICTURE_BYTES + 1 })).toBe("too_large");
  });
});
