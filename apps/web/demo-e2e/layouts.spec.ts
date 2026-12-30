// Choosing how the home screen is arranged (ADR-0156), and asking Bragnan which one suits.
import { expect, test } from "@playwright/test";
import layouts from "../../../contracts/layouts.json";

test("Bragnan suggests arrangements from what one describes, and the person chooses", async ({ page }) => {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto("./account/general/layouts");
  const choice = page.getByTestId("layouts-window");
  const cards = choice.locator("[data-screen] .layout-card");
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

test("a person makes an arrangement of their own, sees what it gives, and cannot keep the same one twice", async ({
  page,
}) => {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  // Where a part is, read at once: it does not glide there.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("./account/home/layouts-make");
  const editor = page.getByTestId("layout-editor");
  const setting = (name: string) => editor.getByRole("radiogroup", { name, exact: true });
  const zone = (kind: string) => editor.locator(`.mini-zone[data-zone="${kind}"]`);
  // What it starts from is in the list already.
  await expect(editor.getByText("This is the same as “Presence”.")).toBeVisible();

  await setting("Your requests").getByRole("radio", { name: "Column on the right" }).click();
  await setting("Sphere").getByRole("radio", { name: "None" }).click();
  await expect(zone("sphere")).toHaveCount(0);
  const frame = (await editor.locator(".mini").boundingBox())!;
  await expect
    .poll(async () => ((await zone("list").boundingBox())!.x - frame.x) / frame.width)
    .toBeGreaterThan(0.75);

  // The sphere is put back with one press, and dragged beside the answer.
  await editor.getByTestId("layout-away").getByRole("button", { name: "Sphere" }).click();
  const ball = (await zone("sphere").boundingBox())!;
  await page.mouse.move(ball.x + ball.width / 2, ball.y + ball.height / 2);
  await page.mouse.down();
  await page.mouse.move(ball.x, ball.y + 20, { steps: 4 });
  const slot = (await editor.locator(".mini-slot", { hasText: "On the side" }).boundingBox())!;
  await page.mouse.move(slot.x + slot.width / 2, slot.y + slot.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(setting("Sphere").getByRole("radio", { name: "On the side" })).toBeChecked();

  // The greeting only shows before anything is asked: the example goes there.
  await expect(zone("greeting")).toHaveCount(0);
  await setting("Message box").getByRole("radio", { name: "In the middle" }).click();
  await expect(zone("greeting")).toHaveCount(1);
});
