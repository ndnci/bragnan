import { expect, test, type Page } from "@playwright/test";
import { ask, started, type Event } from "./play";

const STEPS = [
  "The page loaded again, and my click on “Grant” does not go through. On the form that is open:",
  "1. Question 3: click “Grant”, then Continue.",
  "2. Question 4: click “10k”, then Continue.",
  "3. Question 5: check that the text is there, then Continue.",
  "4. The attached file: choose “plan.pdf” in your files, then Continue.",
  "5. Read it all once more, and send it.",
].join("\n");

const handed: Event = [
  "approval.requested",
  {
    approval_id: "h1",
    tool: "browser_handover",
    title: "Hand the browser to the person",
    risk: "critical",
    summary: STEPS,
    expires_at: 4_000_000_000,
  },
];

/** What the page of the drawing asks when "Add a video" is pressed. */
const ASKS = { id: 1, host: "videos.example.org", multiple: false, folder: false, accept: "video/*" };

/** A browser that the request drives, or the person: the demo has none. Its page is a drawing. */
async function withBrowser(page: Page, asks: object = ASKS) {
  await page.addInitScript((asks) => {
    const told: { path: string; body: unknown }[] = [];
    let frames: EventTarget | undefined;
    const says = (files: unknown) =>
      frames?.dispatchEvent(new MessageEvent("files", { data: JSON.stringify(files) }));
    Object.assign(window, { told });
    // A file goes on the network, where the story answers it: the demo would refuse it.
    const Sends = window.XMLHttpRequest;
    Object.defineProperty(window, "XMLHttpRequest", { get: () => Sends, set: () => undefined });
    let fetch = window.fetch;
    let control = "agent";
    const state = () =>
      Response.json({ open: true, pictures: 0, control, control_until: "2026-12-29T00:18:00Z" });
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      set: (answer: typeof window.fetch) => {
        fetch = async (input, init) => {
          const request = input instanceof Request ? input.clone() : new Request(input, init);
          if (request.url.endsWith("/browser")) return state();
          if (request.url.endsWith("/browser/control")) {
            control = (await request.json()).take ? "person" : "agent";
            return state();
          }
          const at = { url: "https://form.example.org/", title: "A form" };
          if (request.url.endsWith("/browser/input")) {
            const body = await request.json();
            told.push({ path: "input", body });
            if (body.kind === "click" && body.y > 600) says(asks);
            return Response.json(at);
          }
          if (/\/browser\/files\/(give|drop)$/.test(request.url)) {
            const path = request.url.split("/").pop()!;
            const body = await request.json();
            told.push({ path, body });
            if (body.id) says(null);
            return path === "give" ? Response.json(at) : new Response(null, { status: 204 });
          }
          return answer(input, init);
        };
      },
    });
    const drawing = `<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800"><rect width="1280" height="800" fill="#5f7f93"/><text x="80" y="140" font-size="40" fill="#fff">What are you building?</text><text x="80" y="700" font-size="40" fill="#fff">Add a video</text></svg>`;
    const frame = {
      type: "image/svg+xml",
      data: btoa(drawing),
      width: 1280,
      height: 800,
      url: "https://form.example.org/",
      title: "A form",
    };
    let Source = window.EventSource;
    Object.defineProperty(window, "EventSource", {
      configurable: true,
      get: () => Source,
      set: (Demo: typeof EventSource) => {
        class Frames extends EventTarget {
          readyState = 1;
          onerror = null;
          constructor() {
            super();
            // eslint-disable-next-line @typescript-eslint/no-this-alias -- the page speaks through it
            frames = this;
            setTimeout(() => this.dispatchEvent(new MessageEvent("frame", { data: JSON.stringify(frame) })));
          }
          close() {
            this.readyState = 2;
          }
        }
        Source = new Proxy(Demo, {
          construct: (target, [url, init]: [string, EventSourceInit?]) =>
            String(url).endsWith("/browser/frames") ? new Frames() : new target(url, init),
        });
      },
    });
  }, asks);
}

/** The live view, with the person in control; `told` is what the page was told. */
async function driving(page: Page) {
  await ask(page, [...started, handed, ["run.status", { status: "waiting_user" }]]);
  await page.getByTestId("approval-card").getByRole("button", { name: "Open the live view" }).click();
  const live = page.getByRole("dialog", { name: "Live view" });
  await live.getByRole("button", { name: "Take control" }).click();
  await expect(live.getByRole("button", { name: "Give control back" })).toBeVisible();
  const picture = live.getByRole("img", { name: "Picture of the page “A form”" });
  return {
    live,
    picture,
    addVideo: async () => {
      const box = (await picture.boundingBox())!;
      await picture.click({ position: { x: box.width / 8, y: box.height * 0.87 } });
    },
    told: () => page.evaluate(() => (window as unknown as { told: { path: string; body: unknown }[] }).told),
  };
}

for (const [name, size] of [
  ["computer", { width: 1440, height: 800 }],
  ["phone", { width: 390, height: 780 }],
] as const) {
  test(`what to do in the browser stays in sight while the person drives, on a ${name}`, async ({ page }) => {
    await page.setViewportSize(size);
    await withBrowser(page);
    await ask(page, [...started, handed, ["run.status", { status: "waiting_user" }]]);
    await page.getByTestId("approval-card").getByRole("button", { name: "Open the live view" }).click();
    const live = page.getByRole("dialog", { name: "Live view" });
    const steps = live.getByTestId("live-reason");
    await expect(steps).toContainText("5. Read it all once more");
    const picture = live.getByRole("img", { name: "Picture of the page “A form”" });
    await expect(picture).toBeVisible();

    await live.getByRole("button", { name: "Take control" }).click();
    const back = live.getByRole("button", { name: "Give control back" });
    await expect(back).toBeInViewport({ ratio: 1 });
    await expect(steps).toBeInViewport({ ratio: 1 });

    // At the end of the page, and once it was clicked, they are still there.
    await live.getByRole("button", { name: "Send" }).scrollIntoViewIfNeeded();
    await picture.click({ position: { x: 60, y: (await picture.boundingBox())!.height - 20 } });
    await expect(steps).toBeInViewport({ ratio: 1 });
    await expect(back).toBeInViewport({ ratio: 1 });
    // Above the page, never under it.
    await back.click();
    await expect(live.getByTestId("live-status")).toContainText("Your assistant is driving");
  });
}

test("a page that asks for a video gets one of this device, for the site that is named", async ({ page }) => {
  await withBrowser(page);
  let arrive = () => {};
  const arrived = new Promise<void>((done) => (arrive = done));
  const sent: string[] = [];
  await page.route("**/browser/files?*", async (route) => {
    sent.push(new URL(route.request().url()).search);
    await arrived;
    await route.fulfill({ status: 201, json: { ref: "f1" } });
  });
  const { live, addVideo, told } = await driving(page);
  await addVideo();
  const files = live.getByTestId("live-files");
  await expect(files).toContainText("videos.example.org asks for a file");
  await expect(files).toBeInViewport({ ratio: 1 });

  const chooser = page.waitForEvent("filechooser");
  await files.getByRole("button", { name: "Choose on this device" }).click();
  expect((await chooser).isMultiple()).toBe(false);
  await (
    await chooser
  ).setFiles({ name: "Holiday.mp4", mimeType: "video/mp4", buffer: Buffer.from("a video") });
  await expect(files).toContainText("Sending Holiday.mp4");
  arrive();
  await expect(live.getByRole("status").filter({ hasText: "Given to videos.example.org" })).toBeVisible();
  await expect(files).toBeHidden();
  expect(sent).toEqual(["?name=Holiday.mp4&size=7"]);
  expect((await told()).filter((x) => x.path === "give")).toEqual([
    { path: "give", body: { id: 1, refs: ["f1"] } },
  ]);
});

test("nothing is given to the page when the person changes their mind", async ({ page }) => {
  await withBrowser(page);
  const { live, addVideo, told } = await driving(page);
  await addVideo();
  await live.getByRole("button", { name: "Give nothing" }).click();
  await expect(live.getByTestId("live-files")).toBeHidden();
  expect((await told()).at(-1)).toEqual({ path: "drop", body: { id: 1, refs: [] } });
});

test("a page that wants a folder says that it cannot have one", async ({ page }) => {
  await withBrowser(page, { ...ASKS, multiple: true, folder: true });
  const { live, addVideo } = await driving(page);
  await addVideo();
  await expect(live.getByTestId("live-files")).toContainText("wants a whole folder");
  await expect(live.getByRole("button", { name: "Choose on this device" })).toBeHidden();
});

test("a text is pasted in the page, and a file waits for its button", async ({ page }) => {
  await withBrowser(page);
  const { live, picture, addVideo, told } = await driving(page);
  /** What a browser does on Ctrl+V, with this in the clipboard. */
  const paste = (what: { text?: string; file?: string }) =>
    picture.evaluate((img, { text, file }) => {
      const clipboardData = new DataTransfer();
      if (text) clipboardData.setData("text/plain", text);
      if (file) clipboardData.items.add(new File(["x"], file));
      img.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
    }, what);
  await paste({ text: "Two lines\nof text" });
  await expect
    .poll(told)
    .toContainEqual({ path: "input", body: { kind: "text", text: "Two lines\nof text" } });
  await paste({ file: "Holiday.mp4" });
  await expect(page.getByText("The page does not ask for a file yet")).toBeVisible();

  await page.route("**/browser/files?*", (route) => route.fulfill({ status: 201, json: { ref: "f2" } }));
  await addVideo();
  await expect(live.getByTestId("live-files")).toBeVisible();
  await paste({ file: "Holiday.mp4" });
  await expect.poll(told).toContainEqual({ path: "give", body: { id: 1, refs: ["f2"] } });
});
