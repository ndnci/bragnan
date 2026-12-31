import { readdirSync, readFileSync, statSync } from "node:fs";
import { describe, expect, it } from "vitest";
import en from "@bragnan/i18n/messages/en.json";
import contract from "../../../../contracts/backgrounds.json";

const FOLDER = new URL("../../public/backgrounds/", import.meta.url);
const text = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/** The photos that come with Bragnan (ADR-0266). */
describe("the photos behind a page", () => {
  const ids = contract.pictures.map((p) => p.id);

  it("are there whole and small, light, and nothing else is", () => {
    const files = readdirSync(FOLDER).filter((f) => f !== "README.md");
    expect(files.sort()).toEqual(ids.flatMap((id) => [`${id}-small.webp`, `${id}.webp`]).sort());
    for (const id of ids) {
      expect(statSync(new URL(`${id}.webp`, FOLDER)).size, id).toBeLessThan(310_000);
      expect(statSync(new URL(`${id}-small.webp`, FOLDER)).size, id).toBeLessThan(60_000);
    }
    // They are in every installation: few and different, never a collection.
    expect(ids.length).toBeLessThanOrEqual(15);
  });

  it("each have a name, who took it, where it comes from, and their place in the phone app", () => {
    expect(Object.keys(en.pages.behind.photos)).toEqual(ids);
    const credits = text("../../public/backgrounds/README.md");
    const phone = text("../../../mobile/src/ui/pages/photos.ts");
    for (const { id, author, source } of contract.pictures) {
      expect(credits, id).toContain(`| \`${id}\` | ${author} | [Wikimedia Commons](${source}) |`);
      expect(phone, id).toContain(`"/backgrounds/${id}.webp": require(`);
      expect(phone, id).toContain(`/backgrounds/${id}-small.webp")`);
    }
  });
});
