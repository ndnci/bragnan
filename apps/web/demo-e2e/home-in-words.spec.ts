// The home asked for in a conversation (ADR-0310): which devices are meant is on the question, and Permissions has its place.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, goesAs, open, started, succeeded, type Event } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

const TOOL = { tool: "home_command", title: "Command the home" };
const question = (summary: string, more: object = {}): Event => [
  "approval.requested",
  {
    approval_id: "a1",
    ...TOOL,
    risk: "sensitive",
    summary,
    reason: null,
    expires_at: 4_000_000_000,
    ...more,
  },
];
const waits: Event = ["run.status", { status: "waiting_user" }];
const looked: Event[] = [
  ["step.created", { step_id: "s1", kind: "tool", tool: "home_devices", title: "Look at the home" }],
  ["step.updated", { step_id: "s1", status: "succeeded", summary: "Looked at the devices of “Our house”." }],
];

for (const theme of ["light", "dark"] as const) {
  test(`the devices are named before anything changes, ${theme}`, async ({ page }) => {
    const lights = question("Turn off in “Our house”: Ceiling light, Reading lamp", { can_remember: true });
    await ask(page, [...started, ...looked, lights, waits], theme, "Turn off the living room");
    const card = page.getByTestId("approval-card");
    await expect(card).toContainText("Command the home");
    await expect(card).toContainText("Ceiling light, Reading lamp");
    await shot(page, `words-lights-${theme}`);
  });

  test(`a way in is never allowed for longer, ${theme}`, async ({ page }) => {
    const door = question(
      "Unlock in “Our house”: Front door\n\nSomebody could come in. You are asked every time.",
      { risk: "critical", can_remember: false },
    );
    await ask(page, [...started, ...looked, door, waits], theme, "Unlock the front door");
    const card = page.getByTestId("approval-card");
    await expect(card).toContainText("Somebody could come in.");
    await shot(page, `words-door-${theme}`);
    // Accepting everything is offered, as for any action, and says that some always ask: nothing about this one.
    await card.getByRole("button", { name: "For longer" }).click();
    const longer = page.getByTestId("approval-longer");
    await expect(longer.getByRole("group").first()).toContainText(
      "before it opens a lock, a door or a garage",
    );
    await expect(longer.getByRole("menuitem", { name: /^Always/ })).toHaveCount(0);
  });

  test(`what was done at home is one of the steps, ${theme}`, async ({ page }) => {
    const done: Event[] = [
      ["step.created", { step_id: "s2", kind: "tool", ...TOOL }],
      [
        "step.updated",
        {
          step_id: "s2",
          status: "succeeded",
          summary: "Turn off in “Our house”: Ceiling light, Reading lamp",
        },
      ],
    ];
    const told = answer("The living room is off: the ceiling light and the reading lamp.");
    await ask(page, [...started, ...looked, ...done, told, succeeded], theme, "Turn off the living room");
    const card = page.getByTestId("answer-card");
    await card.getByRole("button", { name: "Steps of this request" }).click();
    await expect(page.getByText("Command the home").first()).toBeVisible();
    await shot(page, `words-steps-${theme}`);
  });

  test(`Permissions has the home in a group of its own, ${theme}`, async ({ page }) => {
    const tool = (name: string, title: string, effect: string, risk: string, effective: string) => ({
      ...{ name, title, description: title, effect, risk, effective, can_allow: true },
      ...{ rule: null, rule_origin: null, rule_expires_at: null },
    });
    await goesAs(page, [...started, succeeded], theme, undefined, undefined, {
      "GET /api/v1/tools": {
        tools: [
          tool("home_devices", "Look at the home", "read", "low", "allow"),
          tool("home_command", "Command the home", "write", "sensitive", "ask"),
          tool("web_search", "Search the web", "read", "low", "allow"),
        ],
        ...{ grants: [], halted: false, instance_halted: false, free: false },
      },
    });
    await open(page);
    await page.getByRole("button", { name: /^Account menu/ }).click();
    await page.getByRole("menuitem", { name: "My Bragnan" }).click();
    const mine = page.getByRole("dialog");
    await mine.getByRole("button", { name: "My Bragnan", exact: true }).first().click();
    await mine.getByRole("tab", { name: "Permissions" }).click();
    await mine.getByRole("button", { name: /^Home\b/ }).click();
    const command = mine.getByText("Command the home").first();
    await expect(command).toBeVisible();
    await command.scrollIntoViewIfNeeded();
    await shot(page, `words-permissions-${theme}`);
  });
}
