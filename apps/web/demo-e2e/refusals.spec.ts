// What the server refuses is said, whatever the screen has for it.
import { expect, test, type Page } from "@playwright/test";
import { open } from "./play";

/** Opens the window that adds a provider, on an instance where a server of one's own can be chosen. */
async function adding(page: Page) {
  await page.route("**/demo-data.json", async (route) => {
    const data = await (await route.fetch()).json();
    for (const account of Object.values(data.accounts) as { responses: Record<string, { body: string }> }[]) {
      const catalog = account.responses["GET /api/v1/providers/catalog"];
      if (!catalog) continue;
      const kinds = JSON.parse(catalog.body) as { kind: string }[];
      catalog.body = JSON.stringify(kinds.map((k) => ({ ...k, unavailable: null })));
    }
    await route.fulfill({ json: data });
  });
  await open(page);
  await page.goto("./admin/providers/");
  await page.getByRole("button", { name: "Add a provider" }).first().click();
  const form = page.getByRole("dialog", { name: "Add a provider" });
  await form.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: /OpenAI.compatible server/i }).click();
  return form;
}

/** Answers what is added with a refusal, which the demo does not record. */
const refuse = (page: Page, fields: { field: string; code: string }[]) =>
  page.evaluate((fields) => {
    const before = window.fetch;
    window.fetch = (input, init) => {
      const asked = input instanceof Request ? input : new Request(input, init);
      return asked.method === "POST" && new URL(asked.url).pathname === "/api/v1/providers"
        ? Promise.resolve(
            new Response(JSON.stringify({ code: "validation_failed", title: "No.", status: 422, fields }), {
              status: 422,
              headers: { "content-type": "application/problem+json" },
            }),
          )
        : before(input, init);
    };
  }, fields);

test("a server of one's own that wants a key has a field for it, which says so", async ({ page }) => {
  const form = await adding(page);
  await form.getByRole("textbox", { name: "Server URL" }).fill("https://llm.example.com/v1");
  await expect(form.getByText("Only if your server asks for one.")).toBeVisible();
  await refuse(page, [{ field: "api_key", code: "key_needed" }]);
  await form.getByRole("button", { name: "Test and save" }).click();
  await expect(form.getByText("This server asks for a key: paste it here.")).toBeVisible();
  // Said under its field: not a second time.
  await page.waitForTimeout(1_000);
  await expect(page.getByText("This server asks for a key: paste it here.")).toHaveCount(1);
});

test("a refusal about something the screen has no field for is said all the same", async ({ page }) => {
  const form = await adding(page);
  await form.getByRole("textbox", { name: "Server URL" }).fill("https://llm.example.com/v1");
  await refuse(page, [{ field: "skip_test", code: "key_rejected" }]);
  await form.getByRole("button", { name: "Test and save" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "The provider refused this key." })).toBeVisible();
});
