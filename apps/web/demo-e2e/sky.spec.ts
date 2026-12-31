// Whatever is written on the home screen can be read: the sky and its spheres go by behind it, so that words and signs
// have something of their own under them.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, open, started, succeeded, type Event } from "./play";

/** The words and the signs in the page that the sky shows through. */
const bare = (page: Page) =>
  page.evaluate(() => {
    const alpha = (color: string) => {
      const said = /(?:\/|rgba\([^)]*,)\s*([\d.]+)\)$/.exec(color);
      return color === "transparent" ? 0 : said ? Number(said[1]) : 1;
    };
    const home = document.querySelector("main")!;
    const found = new Set<string>();
    const covered = (el: Element) => {
      let through = 1;
      for (let at: Element | null = el; at && at !== home; at = at.parentElement) {
        const style = getComputedStyle(at);
        if (Number(style.opacity) === 0 || style.visibility === "hidden") return true;
        // The bubble of the sphere is drawn before what it says.
        const before = getComputedStyle(at, "::before");
        if (style.backgroundImage !== "none" || (at.matches(".speech") && before.backgroundImage !== "none"))
          return true;
        through *= 1 - alpha(style.backgroundColor);
      }
      return through < 0.35;
    };
    const look = (el: Element, words: string) => {
      const { width, height } = el.getBoundingClientRect();
      if (width < 2 || height < 2 || el.closest(".sr-only, .hologram, [aria-hidden='true']:not(svg), canvas"))
        return;
      if (!covered(el)) found.add(words);
    };
    const texts = document.createTreeWalker(home, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) {
      const words = texts.currentNode.textContent!.trim();
      if (words) look(texts.currentNode.parentElement!, words.slice(0, 60));
    }
    for (const button of home.querySelectorAll("button, a"))
      if (!button.textContent!.trim())
        look(button, `(${button.getAttribute("aria-label") ?? button.className})`);
    return [...found];
  });

const action = (id: string, title: string): Event[] => [
  ["step.created", { step_id: id, kind: "tool", tool: "web_search", title }],
  ["step.updated", { step_id: id, status: "succeeded", summary: "6 results" }],
];
const working: Event[] = [
  ...started,
  ["run.aloud", { kind: "thought", text: "The dates first, then the weather." }],
  ["run.aloud", { kind: "said", text: "Two evenings are free." }],
  ...action("s1", "Search the web"),
];
const shared: Event[] = [
  ["run.limits", { went_on: 1, went_on_most: 3 }],
  ["run.report", { text: "The hotels are compared, only the pictures are missing." }],
];

const STATES: Record<string, Event[]> = {
  "a request at work": [...working, ...shared],
  "an answer being checked": [
    ...working,
    ["run.check", { state: "checking", points: [{ text: "Four days.", holds: null }], corrections: 0 }],
  ],
  "an answer": [...working, ...shared, answer("Pack light shoes and a rain jacket."), succeeded],
  "a request at a limit": [
    ...working,
    ["run.choices", { reason: "max_steps", choices: [], limit: true }],
    ["run.status", { status: "paused" }],
  ],
  "a request that failed": [
    ...working,
    ["run.status", { status: "failed", error: { code: "internal", message: "The model is out of order." } }],
  ],
  "a request handed over": [
    [
      "run.status",
      {
        status: "queued",
        handed_by: { id: "0199aaaa-0000-7000-8000-000000000001", request: "Plan the trip" },
      },
    ],
    ...working,
    answer("Pack light shoes."),
    succeeded,
  ],
};
/** What the demo knows nothing of: a topic of two questions, and a message sent in two wordings. */
async function inTopic(page: Page) {
  await page.addInitScript(() => {
    let fetch = window.fetch;
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      set: (real: typeof window.fetch) => {
        fetch = async (input, init) => {
          const { url } = input instanceof Request ? input : new Request(input, init);
          const id = /\/runs\/([^/]+)\/topic$/.exec(url)?.[1];
          if (!id) return real(input, init);
          const other = "0199aaaa-0000-7000-8000-000000000009";
          const one = (run_id: string, versions: string[]) => ({
            conversation_id: other,
            created_at: "2026-12-29T09:00:00Z",
            question: "What should I prepare?",
            run_id,
            status: "succeeded",
            versions,
          });
          return Response.json({
            context_id: null,
            title: "Choose how to show the trip to Lisbon",
            requests: [one(id, [id, other]), one(other, [])],
          });
        };
      },
    });
  });
}

for (const [where, size] of Object.entries({
  phone: { width: 390, height: 844 },
  computer: { width: 1440, height: 900 },
})) {
  test.describe(where, () => {
    test.use({ viewport: size });
    test("nothing asked yet", async ({ page }) => {
      await open(page);
      await page.waitForTimeout(1500);
      expect(await bare(page)).toEqual([]);
    });
    for (const [name, events] of Object.entries(STATES))
      test(name, async ({ page }) => {
        await inTopic(page);
        await ask(page, events, process.env.SKY_THEME as "light" | undefined);
        await expect(page.getByTestId("work-log")).toBeVisible();
        await page.waitForTimeout(1500);
        if (process.env.SKY_SHOTS)
          await page.screenshot({
            path: `${process.env.SKY_SHOTS}/${where}-${name.replaceAll(" ", "-")}.png`,
          });
        expect(await bare(page)).toEqual([]);
      });
    for (const layout of ["presence-thread", "presence-wide"])
      test(`an answer, arranged as ${layout}`, async ({ page }) => {
        await ask(page, STATES["an answer"]!, "light", undefined, { home_layout: layout });
        await expect(page.getByText("Pack light shoes and a rain jacket.").first()).toBeVisible();
        await page.waitForTimeout(1500);
        if (process.env.SKY_SHOTS)
          await page.screenshot({ path: `${process.env.SKY_SHOTS}/${where}-${layout}.png` });
        expect(await bare(page)).toEqual([]);
      });
  });
}

/** The folded lines above the answer that something else of the app covers, in part or whole. */
const covered = async (page: Page) => {
  // The note of the demo floats over the page in a low window: no instance has it.
  await page
    .locator(".demo-note")
    .evaluateAll((notes) => notes.forEach((n) => (n.style.visibility = "hidden")));
  return page.evaluate(() =>
    [...document.querySelectorAll(".run-page > .work-log > .work-log-head")].flatMap((head) => {
      const { left, top, bottom } = head.getBoundingClientRect();
      const whole = [top + 2, bottom - 2].every((y) =>
        head.contains(document.elementFromPoint(left + 20, y)),
      );
      return whole ? [] : [head.textContent!.trim()];
    }),
  );
};

for (const [where, size] of Object.entries({
  "a window of half a screen": { width: 900, height: 1000 },
  "a wide window that is not high": { width: 1200, height: 760 },
}))
  test.describe(where, () => {
    test.use({ viewport: size });
    test("a long answer covers none of the lines above it", async ({ page }) => {
      const long = Array.from({ length: 14 }, (_, i) => `Point ${i + 1}: light shoes and a rain jacket.`);
      await ask(page, [...working, ...shared, answer(long.join("\n\n")), succeeded]);
      await expect(page.getByTestId("work-log").locator("button").first()).toHaveAttribute(
        "aria-expanded",
        "false",
        { timeout: 30_000 },
      );
      await expect(page.getByText("Point 14").first()).toBeVisible();
      await page.waitForTimeout(1500);
      expect(await covered(page)).toEqual([]);
    });
  });

for (const [where, size] of Object.entries({
  "a laptop": { width: 1440, height: 900 },
  "a low window": { width: 1200, height: 720 },
}))
  test.describe(where, () => {
    test.use({ viewport: size });
    test("an answer has room while it is written, whatever is open above it", async ({ page }) => {
      const long = Array.from({ length: 14 }, (_, i) => `Point ${i + 1}: light shoes and a rain jacket.`);
      await ask(page, [...working, ...shared, answer(long.join("\n\n"))]);
      // Not the card of what it says before it acts, which goes to the log as soon as it does.
      const card = page.locator(".run-page > .answer-card").filter({ hasText: "Point 1:" });
      await expect(card).toBeVisible();
      await expect(page.getByTestId("work-log")).toHaveAttribute("data-open");
      await expect
        .poll(async () => (await card.boundingBox())!.height, { timeout: 20_000 })
        .toBeGreaterThan(125);
      const [answered, box] = [
        await card.boundingBox(),
        await page.locator('[data-guide="composer"]').boundingBox(),
      ];
      expect(answered!.y + answered!.height).toBeLessThanOrEqual(box!.y);
      expect(await covered(page)).toEqual([]);
    });
  });

test("the name of a planet is above the greeting", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page);
  const name = page.getByTestId("planet-name");
  // The planets drift: the pointer looks for one, as a person does.
  const found = async () => {
    for (let y = 90; y < 640; y += 45)
      for (let x = 30; x < 1420; x += 45) {
        await page.mouse.move(x, y);
        if (await name.isVisible()) return true;
      }
    return false;
  };
  await expect.poll(found, { timeout: 60_000 }).toBe(true);
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/planet-name.png` });
  // Where that planet would be behind the greeting.
  const above = await name.evaluate((label) => {
    const { left, top, width, height } = document.querySelector("main h1")!.getBoundingClientRect();
    const [x, y] = [left + width / 2, top + height / 2];
    Object.assign(label.style, { left: `${x}px`, top: `${y - 8}px`, pointerEvents: "auto" });
    return document.elementFromPoint(x, y) === label;
  });
  if (process.env.SKY_SHOTS)
    await page.screenshot({ path: `${process.env.SKY_SHOTS}/planet-name-greeting.png` });
  expect(above).toBe(true);
});

// A phone takes the graphics of an app that is left; an iPhone may keep them, and the home screen had no sphere any more.
test.describe("the device takes the graphics back", () => {
  const sphere = (page: Page) => page.locator('[data-testid="universe"] canvas');
  /** The scene is made: it gave the canvas its size. */
  const drawn = async (page: Page) => {
    await expect(sphere(page)).toHaveAttribute("style", /width:/);
    const lost = await sphere(page).evaluate(
      (c: HTMLCanvasElement) => c.getContext("webgl2")?.isContextLost() ?? true,
    );
    expect(lost).toBe(false);
  };

  test("the sphere is drawn again", async ({ page }) => {
    await open(page);
    await drawn(page);
    await sphere(page).evaluate((c: HTMLCanvasElement) => {
      c.dataset.before = "";
      c.getContext("webgl2")!.getExtension("WEBGL_lose_context")!.loseContext();
    });
    // Another canvas takes its place.
    await expect(sphere(page)).not.toHaveAttribute("data-before");
    await drawn(page);
  });

  test("the page stays when that happens while the sphere is being made", async ({ page }) => {
    await page.addInitScript(() => {
      const get = HTMLCanvasElement.prototype.getContext as (...given: unknown[]) => RenderingContext | null;
      let first = true;
      HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, ...given: unknown[]) {
        const context = get.apply(this, given);
        if (first && context instanceof WebGL2RenderingContext && this.closest('[data-testid="universe"]')) {
          first = false;
          this.ownerDocument.documentElement.dataset.taken = "";
          context.getExtension("WEBGL_lose_context")!.loseContext();
        }
        return context;
      } as typeof HTMLCanvasElement.prototype.getContext;
    });
    await open(page);
    await expect(page.locator("html[data-taken]")).toHaveCount(1);
    await drawn(page);
    await expect(page.locator("main h1")).toBeVisible();
  });
});
