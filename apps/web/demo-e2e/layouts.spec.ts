// Choosing how the home screen is arranged (ADR-0156), and asking Bragnan which one suits.
import { expect, test } from "@playwright/test";
import layouts from "../../../contracts/layouts.json";

test("Bragnan suggests arrangements from what one describes, and the person chooses", async ({ page }) => {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto("./account/general/layouts");
  const choice = page.getByTestId("layouts-window");
  const cards = choice.locator(".layout-card");
  await expect(cards).toHaveCount(layouts.layouts.length);

  await choice.getByRole("searchbox").fill("a thread in the middle, without the sphere");
  await choice.getByRole("button", { name: "Ask Bragnan" }).click();
  const suggested = choice.getByTestId("layouts-suggested");
  await expect(suggested.getByRole("status")).toContainText("Bragnan suggests");
  expect(await cards.count()).toBeLessThan(layouts.layouts.length);
  await expect(suggested.getByTestId("layout-classic")).toBeVisible();

  // What is said of it is read whole, above its button.
  const card = suggested.getByTestId("layout-classic");
  const said = (await card.locator("p").last().boundingBox())!;
  const button = (await card.getByRole("button", { name: "Choose: Classic" }).boundingBox())!;
  expect(said.y + said.height).toBeLessThanOrEqual(button.y);

  await suggested.getByRole("button", { name: "Choose: Classic" }).click();
  await expect(suggested.getByTestId("layout-classic")).toHaveAttribute("aria-current", "true");

  await suggested.getByRole("button", { name: "Show them all" }).click();
  await expect(suggested).toHaveCount(0);
  // Nothing on the way was refused: a visitor would have read that it is not part of the demo.
  await expect(page.getByText("Not part of the demo")).toHaveCount(0);
});
