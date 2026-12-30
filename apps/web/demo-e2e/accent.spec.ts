// The colour of the interface (ADR-0258): chosen in My Bragnan, on the whole page at once.
import { expect, test, type Page } from "@playwright/test";
import contract from "../../../contracts/accents.json";

const shades = (id: string) => contract.accents.find((a) => a.id === id)!.shades;
const rgb = (hex: string) => `rgb(${[1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)).join(", ")})`;
/** What a link is written in. */
const written = (page: Page) =>
  page.evaluate(() => {
    const word = document.body.appendChild(document.createElement("i"));
    word.style.color = "var(--accent)";
    const { color } = getComputedStyle(word);
    word.remove();
    return color;
  });

for (const [scheme, shade] of [
  ["dark", 3],
  ["light", 7],
] as const)
  test(`a colour is chosen by its name, ${scheme}`, async ({ page }) => {
    await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
    await page.goto("./account/general");
    const picker = page.getByTestId("accent-picker");
    const colours = picker.getByRole("radio");
    await expect(colours).toHaveCount(contract.accents.length);
    await expect(picker.getByRole("radio", { name: "Violet" })).toBeChecked();
    await expect(picker).toContainText("Default here");
    // The demo's person chose the dark theme.
    if (scheme === "light") {
      const theme = page.getByRole("combobox", { name: "Theme" });
      await theme.click();
      await page.getByRole("option", { name: "Light" }).click();
      await expect(theme).toHaveText("Light");
    }
    await expect(page.locator("html")).toHaveAttribute("data-mantine-color-scheme", scheme);
    await expect.poll(() => written(page)).toBe(rgb(shades("violet")[shade]!));

    await picker.getByRole("radio", { name: "Teal" }).click();
    await expect(picker.getByRole("radio", { name: "Teal" })).toBeChecked();
    await expect.poll(() => written(page)).toBe(rgb(shades("teal")[shade]!));
    // Mantine's own components too.
    const seventh = await page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--mantine-color-accent-7").trim(),
    );
    expect(seventh).toBe(shades("teal")[7]);

    await picker.getByRole("button", { name: /Go back to the default/ }).click();
    await expect.poll(() => written(page)).toBe(rgb(shades("violet")[shade]!));
    await expect(page.getByText("Not part of the demo")).toHaveCount(0);
  });
