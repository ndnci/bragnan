// Dictating where the browser is slow, or says nothing: what a phone does.
import { expect, test, type Page } from "@playwright/test";
import { open } from "./play";

type Recognizes = {
  /** How long the microphone takes to open, in milliseconds; `null`: it never does, the first time. */
  opens: number | null;
  /** Whether the end is told once it is asked to stop. */
  ends: boolean;
};

async function dictates(page: Page, how: Recognizes) {
  await page.addInitScript(({ opens, ends }: Recognizes) => {
    let times = 0;
    class Recognition {
      onstart?: () => void;
      onresult?: (e: { results: unknown[] }) => void;
      onend?: () => void;
      private begun = false;
      private timer = 0;
      start() {
        times++;
        if (opens === null && times === 1) return;
        this.timer = window.setTimeout(() => {
          this.begun = true;
          this.onstart?.();
          this.onresult?.({
            results: [Object.assign([{ transcript: "buy bread tonight" }], { isFinal: false })],
          });
        }, opens ?? 0);
      }
      stop() {
        window.clearTimeout(this.timer);
        if (ends || !this.begun) this.onend?.();
      }
      abort() {
        window.clearTimeout(this.timer);
        this.onend?.();
      }
    }
    Object.assign(window, { SpeechRecognition: Recognition, webkitSpeechRecognition: Recognition });
  }, how);
  // What the browser does with the voice was read already.
  await page.route("**/demo-data.json", async (route) => {
    const data = await (await route.fetch()).text();
    await route.fulfill({
      contentType: "application/json",
      body: data.replaceAll('\\"system_told\\":false', '\\"system_told\\":true'),
    });
  });
  await open(page);
  await mic(page).click();
}

const mic = (page: Page) => page.getByRole("button", { name: /^Voice input/ });
const finish = (page: Page) => page.getByRole("button", { name: "Finish", exact: true });
const words = (page: Page) => page.getByTestId("voice-words");
const message = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });

test("a finger lifted before the microphone is open does not end the dictation", async ({ page }) => {
  await dictates(page, { opens: 1_000, ends: true });
  await expect(words(page)).toContainText("buy bread tonight");
  await finish(page).click();
  await expect(message(page)).toHaveValue("buy bread tonight");
  await message(page).fill("");

  // Pressed for longer than a click, on a microphone that takes its time.
  const button = (await mic(page).boundingBox())!;
  await page.mouse.move(button.x + button.width / 2, button.y + button.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(700);
  await page.mouse.up();
  await expect(words(page)).toContainText("buy bread tonight");
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");

  // Held while it listens, letting go ends it.
  await finish(page).click();
  await message(page).fill("");
  await page.mouse.move(button.x + button.width / 2, button.y + button.height / 2);
  await page.mouse.down();
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
  await page.waitForTimeout(700);
  await page.mouse.up();
  await expect(message(page)).toHaveValue("buy bread tonight");
});

test("a microphone that does not open says so, and starts again", async ({ page }) => {
  await dictates(page, { opens: null, ends: true });
  const trouble = page.getByTestId("voice-trouble");
  await expect(trouble).toContainText("The microphone has not opened yet");
  await trouble.getByRole("button", { name: "Start again" }).click();
  await expect(words(page)).toContainText("buy bread tonight");
  await expect(trouble).toHaveCount(0);
  await finish(page).click();
  await expect(message(page)).toHaveValue("buy bread tonight");
});

test("the words are kept when the recognition never says it ended", async ({ page }) => {
  await dictates(page, { opens: 0, ends: false });
  await expect(words(page)).toContainText("buy bread tonight");
  await finish(page).click();
  await expect(message(page)).toHaveValue("buy bread tonight");
});
