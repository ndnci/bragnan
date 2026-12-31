import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import type { Locator, Page } from "@playwright/test";

/** What a picture of the release notes points at (ADR-0279): places are read from the page, never guessed. */
export interface Marks {
  /** A frame around it. */
  box?: Locator[];
  /** An arrow to it. */
  arrow?: Locator[];
  /** What stays sharp; the rest is blurred. */
  focus?: Locator[];
  /** Only this part of the screen, with some room around it. */
  crop?: Locator;
}

/**
 * Takes `<file>-light.png` and `<file>-dark.png`, with `<file>-<theme>.json` that says where the marks go.
 * `show` puts the screen in a theme, in the state to show. Then, for each theme:
 *
 *     scripts/release-pictures.py mark FILE-light.png MARKED-light.png --marks FILE-light.json
 */
export async function takeForNotes(
  page: Page,
  file: string,
  show: (theme: "light" | "dark") => Promise<void>,
  marks: Marks = {},
) {
  mkdirSync(dirname(file), { recursive: true });
  const scale = await page.evaluate(() => window.devicePixelRatio);
  for (const theme of ["light", "dark"] as const) {
    await show(theme);
    const place = async (what: Locator, around = 0) => {
      const box = await what.boundingBox();
      if (!box) throw new Error(`${String(what)} is not on the screen: nothing can point at it`);
      const { x, y, width, height } = box;
      return [x - around, y - around, width + 2 * around, height + 2 * around].map((v) => v * scale);
    };
    const places = (list: Locator[] = []) => Promise.all(list.map((what) => place(what)));
    const found = {
      box: await places(marks.box),
      arrow: await places(marks.arrow),
      focus: await places(marks.focus),
      crop: marks.crop ? await place(marks.crop, 24) : null,
    };
    await page.screenshot({ path: `${file}-${theme}.png`, animations: "disabled", caret: "hide" });
    writeFileSync(`${file}-${theme}.json`, JSON.stringify(found));
  }
}
