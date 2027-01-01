// A shared space in My Bragnan, People: its settings are in a window of their own, and somebody who has an account is found by name.
import { expect, test, type Page } from "@playwright/test";

/** To look at it, with a folder in SKY_SHOTS. */
const shot = async (page: Page, name: string) => {
  const at = process.env.SKY_SHOTS;
  if (at) await page.screenshot({ path: `${at}/${name}.png` });
};

async function open(page: Page, theme = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    const body = (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`);
    await route.fulfill({ response, body });
  });
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme === "dark" ? "dark" : "light" });
  await page.goto("./account/people");
}

for (const theme of ["light", "dark"])
  for (const phone of [false, true])
    test(`settings of a space and inviting into it: ${theme}, ${phone ? "phone" : "wide"}`, async ({
      page,
    }) => {
      const at = `${theme}-${phone ? "phone" : "wide"}`;
      if (phone) await page.setViewportSize({ width: 390, height: 844 });
      await open(page, theme);
      const space = page.getByRole("group", { name: "Our house" });
      await expect(space.getByRole("list", { name: "Members of Our house" })).toContainText("Nora");
      // What is set for the space is not in its card.
      await expect(space).not.toContainText("Choosing a model per message");
      await shot(page, `people-${at}`);

      await space.getByRole("button", { name: "Settings of Our house" }).click();
      const settings = page.getByRole("dialog", { name: "Settings of Our house" });
      await expect(settings).toContainText("Choosing a model per message");
      await expect(settings).toContainText("Instructions");
      await shot(page, `people-settings-${at}`);
      await page.keyboard.press("Escape");
      await expect(settings).toHaveCount(0);

      await space.getByRole("button", { name: "Invite someone to Our house" }).click();
      const invite = page.getByRole("dialog", { name: "Invite someone to Our house" });
      await invite.getByRole("combobox", { name: "Who" }).click();
      await expect(page.getByRole("option")).toHaveCount(5);
      await shot(page, `people-invite-${at}`);
      await page.getByRole("textbox", { name: "Search this list" }).fill("grace");
      await expect(page.getByRole("option")).toHaveCount(1);
      await page.getByRole("option", { name: "Grace Martin" }).click();
      await shot(page, `people-chosen-${at}`);
      await invite.getByRole("button", { name: "Invite", exact: true }).click();
      await expect(invite).toHaveCount(0);
      const waiting = page.getByRole("listitem").filter({ hasText: "Grace Martin" });
      await expect(waiting).toContainText("Our house, Member");
      await waiting.scrollIntoViewIfNeeded();
      await shot(page, `people-waiting-${at}`);

      // By email, nothing is asked about where: it is this space.
      await space.getByRole("button", { name: "Invite someone to Our house" }).click();
      await invite.getByText("By email", { exact: true }).click();
      await expect(invite.getByRole("textbox", { name: "Their email" })).toBeVisible();
      await expect(invite.getByText("Into", { exact: true })).toHaveCount(0);
      await shot(page, `people-email-${at}`);
    });
