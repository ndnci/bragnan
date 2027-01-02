// A feature that the person took out of their menus comes back from a card of the answer (ADR-0140, ADR-0238).
import { expect, test, type Page } from "@playwright/test";
import { answer, goesAs, open, started, succeeded, type Event } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

const ID = "0197a000-0000-7000-8000-000000000238";
const REQUEST = "Where are my tables?";
const EVENTS: Event[] = [
  ...started,
  ["step.created", { step_id: "s1", kind: "tool", tool: "propose_setting", title: "Propose a setting" }],
  [
    "step.updated",
    {
      step_id: "s1",
      status: "succeeded",
      summary: "Proposed: Tables",
      subject: { kind: "proposal", id: ID },
    },
  ],
  answer("You took **Tables** out of your menus. They still work, and everything in them is still there."),
  succeeded,
];
const CARD = {
  id: ID,
  kind: "show",
  target: "tables",
  section: "offered",
  path: "/settings/features",
  name: "Tables",
  about: "Lists with columns of your choice: text, numbers, dates, choices, files.",
  changes: [],
  wanted: {},
  note: "You were looking for your tables.",
  outside: false,
  step: "apply",
  command: null,
  needs_password: false,
  has_password: true,
  status: "open",
  mine: true,
  user_name: "Alex Demo",
  run_id: null,
  created_at: new Date().toISOString(),
  decided_at: null,
};

for (const theme of ["light", "dark"] as const)
  test(`a hidden feature comes back from a card, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
    const me = { user: { preferences: { hidden_features: ["tables"] } } };
    await goesAs(page, EVENTS, theme, REQUEST, me, { [`GET /api/v1/proposals/${ID}`]: CARD });
    await open(page);
    await page.getByRole("textbox", { name: "Message Bragnan" }).fill(REQUEST);
    await page.getByRole("button", { name: "Send", exact: true }).click();

    const card = page.getByTestId("proposal");
    await expect(card).toContainText("Tables");
    await expect(card).toContainText("It already works");
    await expect(page.getByTestId("agent-reply")).toBeVisible({ timeout: 30_000 });
    await shot(page, `hidden-card-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await card.scrollIntoViewIfNeeded();
    await shot(page, `hidden-card-phone-${theme}`);
    await page.setViewportSize({ width: 1440, height: 900 });
    await card.getByRole("button", { name: "Show it in my menus" }).click();
    await expect(page.getByText("Tables is back in your menus.")).toBeVisible();
    await shot(page, `hidden-shown-${theme}`);
  });
