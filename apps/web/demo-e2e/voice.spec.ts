// Dictating where the browser is slow, or says nothing: what a phone does.
import { expect, test, type Page } from "@playwright/test";
import { open } from "./play";

/** What the test tells the microphone of the page. */
type Told = { openMicrophone?: () => void };

type Recognizes = {
  /** When the microphone opens: at once, once the test says so (`opens`), or never the first time. */
  opens: "at once" | "when told" | "never at first";
  /** Whether the end is told once it is asked to stop. */
  ends: boolean;
};

async function dictates(
  page: Page,
  how: Recognizes,
  { server = false, silent = server }: { server?: boolean; silent?: boolean } = {},
) {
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
        if (opens === "never at first" && times === 1) return;
        const open = () => {
          this.begun = true;
          this.onstart?.();
          this.onresult?.({
            results: [Object.assign([{ transcript: "buy bread tonight" }], { isFinal: false })],
          });
        };
        if (opens === "when told") (window as Told).openMicrophone = open;
        else this.timer = window.setTimeout(open, 0);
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
      body: data
        .replaceAll('\\"system_told\\":false', '\\"system_told\\":true')
        .replaceAll(/(\\"local_available\\":)\w+/g, `$1${server}`),
    });
  });
  if (silent) await microphone(page);
  await open(page);
  await mic(page).click();
}

/** A microphone that opens at once, for what this server listens to: a silent sound. */
const microphone = (page: Page) =>
  page.addInitScript(() => {
    Object.defineProperty(navigator, "mediaDevices", {
      value: {
        getUserMedia: () => Promise.resolve(new AudioContext().createMediaStreamDestination().stream),
      },
    });
  });

/** The microphone opens, however long the page took to ask for it. */
const opens = (page: Page) =>
  page.waitForFunction(() => {
    const told = window as Told;
    const open = told.openMicrophone;
    delete told.openMicrophone;
    open?.();
    return open !== undefined;
  });

const mic = (page: Page) => page.getByRole("button", { name: /^Voice input/ });
const finish = (page: Page) => page.getByRole("button", { name: "Finish", exact: true });
const words = (page: Page) => page.getByTestId("voice-words");
const message = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });

test("a finger lifted before the microphone is open does not end the dictation", async ({ page }) => {
  await dictates(page, { opens: "when told", ends: true });
  await opens(page);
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
  await opens(page);
  await expect(words(page)).toContainText("buy bread tonight");
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");

  // Held while it listens, letting go ends it.
  await finish(page).click();
  await message(page).fill("");
  await page.mouse.move(button.x + button.width / 2, button.y + button.height / 2);
  await page.mouse.down();
  await opens(page);
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
  await page.waitForTimeout(700);
  await page.mouse.up();
  await expect(message(page)).toHaveValue("buy bread tonight");
});

test("a microphone that does not open says so, and starts again", async ({ page }) => {
  await dictates(page, { opens: "never at first", ends: true });
  const trouble = page.getByTestId("voice-trouble");
  await expect(trouble).toContainText("The microphone has not opened yet");
  await trouble.getByRole("button", { name: "Start again" }).click();
  await expect(words(page)).toContainText("buy bread tonight");
  await expect(trouble).toHaveCount(0);
  await finish(page).click();
  await expect(message(page)).toHaveValue("buy bread tonight");
});

test("the words are kept when the recognition never says it ended", async ({ page }) => {
  await dictates(page, { opens: "at once", ends: false });
  await expect(words(page)).toContainText("buy bread tonight");
  await finish(page).click();
  await expect(message(page)).toHaveValue("buy bread tonight");
});

test.describe("an iPhone whose recognition is at fault", () => {
  test.use({
    userAgent:
      "Mozilla/5.0 (iPhone; CPU iPhone OS 27_2_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/159.0.0.0 Mobile/15E148 Safari/604.1",
    viewport: { width: 390, height: 844 },
  });

  test("says what to do when this server cannot listen", async ({ page }) => {
    await dictates(page, { opens: "never at first", ends: true });
    const trouble = page.getByTestId("voice-trouble");
    await expect(trouble).toContainText("a fault of iPhones and iPads since iOS 27");
    await expect(trouble.getByRole("button", { name: "Dictate with Bragnan" })).toHaveCount(0);
    await trouble.getByRole("button", { name: "Turn on" }).click();
    await expect(page).toHaveURL(/\/admin\/voices/);
  });

  test("does not use it when this server can listen", async ({ page }) => {
    await dictates(page, { opens: "never at first", ends: true }, { server: true });
    // The recording begins: the recognition of the page, which would stay silent, was not started.
    await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
    await expect(page.getByTestId("voice-trouble")).toHaveCount(0);
  });
});

test("where the browser stays silent, this server listens in one click", async ({ page }) => {
  await dictates(page, { opens: "never at first", ends: true }, { server: true });
  const trouble = page.getByTestId("voice-trouble");
  await expect(trouble).toContainText("The microphone has not opened yet");
  await trouble.getByRole("button", { name: "Dictate with Bragnan" }).click();
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
  await expect(trouble).toHaveCount(0);
});

/** Somebody who never pauses, and a server that writes down each recording it receives, or is out of reach. */
async function speaksToTheServer(page: Page) {
  await page.clock.install();
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "mediaDevices", {
      value: {
        getUserMedia: () => {
          const sound = new AudioContext();
          const [voice, out] = [sound.createOscillator(), sound.createMediaStreamDestination()];
          voice.connect(out);
          voice.start();
          return Promise.resolve(out.stream);
        },
      },
    });
  });
  await dictates(page, { opens: "never at first", ends: true }, { server: true, silent: false });
  await answers(page, ["Buy bread", "and milk", "tonight."]);
  await page.getByTestId("voice-trouble").getByRole("button", { name: "Dictate with Bragnan" }).click();
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
}

/** What the server writes down, recording after recording; then nothing more is heard. What it is only asked to look at is not one of them. */
const answers = (page: Page, texts: string[]) =>
  page.evaluate((words) => {
    const told = window as unknown as { down: boolean; slow: boolean; received: number };
    const ask = window.fetch;
    Object.assign(told, { down: false, slow: false, received: 0 });
    window.fetch = async (input, init) => {
      const to = input instanceof Request ? input.url : String(input);
      if (!to.includes("/voice/transcribe")) return ask(input, init);
      if (to.includes("preview=true") && !told.down) return Response.json({ text: "Buy bre" });
      const type = new Headers(input instanceof Request ? input.headers : init?.headers).get("content-type");
      if (told.down || (told.slow && type !== "audio/wav")) throw new TypeError("Failed to fetch");
      return Response.json({ text: words[told.received++] ?? "" });
    };
  }, texts);

/** Somebody speaks for a moment, then half a minute goes by at once: a piece is cut. */
async function speaksOn(page: Page) {
  await page.waitForTimeout(1500);
  await page.clock.fastForward(28_000);
  await page.waitForTimeout(500);
}
const down = (page: Page, is: boolean) =>
  page.evaluate((d) => Object.assign(window as unknown as { down: boolean }, { down: d }), is);

test("a long dictation is written down while the person still speaks", async ({ page }) => {
  await speaksToTheServer(page);
  // The words appear while they are said, before the piece is over.
  await expect(words(page)).toHaveText("Buy bre");
  await speaksOn(page);
  // The first half minute is there, and it still listens.
  await expect(words(page)).toContainText("Buy bread");
  await expect(page.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening");
  await speaksOn(page);
  await expect(words(page)).toContainText("Buy bread and milk");
  await finish(page).click();
  await expect(message(page)).toHaveValue("Buy bread and milk tonight.");
});

/** Every recording is a real sound of sixteen seconds, however slowly this computer plays and records. */
const recordsSixteenSeconds = (page: Page) =>
  page.addInitScript(() => {
    const [rate, samples] = [16_000, 16_000 * 16];
    const file = new DataView(new ArrayBuffer(44 + samples * 2));
    const word = (at: number, text: string) => {
      for (let i = 0; i < text.length; i++) file.setUint8(at + i, text.charCodeAt(i));
    };
    word(0, "RIFF");
    file.setUint32(4, 36 + samples * 2, true);
    word(8, "WAVEfmt ");
    file.setUint32(16, 16, true);
    file.setUint16(20, 1, true);
    file.setUint16(22, 1, true);
    file.setUint32(24, rate, true);
    file.setUint32(28, rate * 2, true);
    file.setUint16(32, 2, true);
    file.setUint16(34, 16, true);
    word(36, "data");
    file.setUint32(40, samples * 2, true);
    for (let i = 0; i < samples; i++) file.setInt16(44 + i * 2, 9000 * Math.sin(i / 6), true);
    window.MediaRecorder = class {
      static isTypeSupported = () => true;
      state = "inactive";
      ondataavailable?: (e: { data: Blob }) => void;
      onstop?: () => void;
      start() {
        this.state = "recording";
      }
      stop() {
        this.state = "inactive";
        this.ondataavailable?.({ data: new Blob([file]) });
        this.onstop?.();
      }
    } as unknown as typeof MediaRecorder;
  });

test("what is too much at once for the server is sent again in smaller parts", async ({ page }) => {
  await recordsSixteenSeconds(page);
  await speaksToTheServer(page);
  await page.evaluate(() => Object.assign(window, { slow: true }));
  await finish(page).click();
  await expect(message(page)).toHaveValue("Buy bread and milk");
  await expect(page.getByTestId("voice-kept")).toHaveCount(0);
});

test("what was said is kept when the server does not answer", async ({ page }) => {
  await speaksToTheServer(page);
  await speaksOn(page);
  await expect(words(page)).toContainText("Buy bread");
  await down(page, true);
  await speaksOn(page);
  await finish(page).click();
  const kept = page.getByTestId("voice-kept");
  await expect(kept).toContainText("What you said is kept");
  await expect(kept).toContainText("Buy bread");
  // Still out of reach: still kept.
  await kept.getByRole("button", { name: "Try again" }).click();
  await expect(kept).toContainText("What you said is kept");
  await down(page, false);
  await kept.getByRole("button", { name: "Try again" }).click();
  await expect(message(page)).toHaveValue("Buy bread and milk tonight.");
  await expect(kept).toHaveCount(0);
});

test("what was said waits on this device when the page is closed", async ({ page }) => {
  await speaksToTheServer(page);
  await speaksOn(page);
  await expect(words(page)).toContainText("Buy bread");
  await down(page, true);
  await finish(page).click();
  const kept = page.getByTestId("voice-kept");
  await expect(kept).toContainText("kept on this device");
  await page.reload();
  await expect(kept).toContainText("Something you dictated is not written down yet.");
  await expect(kept).toContainText("Buy bread");
  await answers(page, ["and milk."]);
  await kept.getByRole("button", { name: "Try again" }).click();
  await expect(message(page)).toHaveValue("Buy bread and milk.");
  // Written down: nothing of it stays.
  await page.reload();
  await expect(mic(page)).toBeVisible();
  await page.clock.fastForward(2000);
  await expect(kept).toHaveCount(0);
});

test("the words that are there can be kept without the rest", async ({ page }) => {
  await speaksToTheServer(page);
  await speaksOn(page);
  await expect(words(page)).toContainText("Buy bread");
  await down(page, true);
  await finish(page).click();
  await page.getByTestId("voice-kept").getByRole("button", { name: "Keep these words only" }).click();
  await expect(message(page)).toHaveValue("Buy bread");
  await expect(page.getByTestId("voice-kept")).toHaveCount(0);
});
