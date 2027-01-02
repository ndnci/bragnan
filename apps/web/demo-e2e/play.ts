// Plays the demo's recording with other events: one story per test.
import { expect, type Page } from "@playwright/test";

export type Event = [type: string, payload: unknown];

export const started: Event[] = [
  ["run.status", { status: "queued" }],
  ["run.status", { status: "running" }],
];
export const answer = (content: string): Event => ["message.created", { role: "agent", content }];
export const succeeded: Event = ["run.status", { status: "succeeded" }];

/** One the demo has an answer to. */
export const REQUEST = "What should I prepare before the trip to Lisbon?";

/** Opens the demo in English, as it is. */
export async function open(page: Page) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto("./");
  await expect(page.locator('[data-guide="sphere"]')).toBeVisible();
}

/** From now on, every request of the demo goes as `events` say. `me` is added to what it knows of the account, `known` to its answers. */
export async function goesAs(
  page: Page,
  events: Event[],
  theme?: "dark" | "light",
  request = REQUEST,
  me?: Record<string, unknown>,
  known: Record<string, unknown> = {},
) {
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    const body = await response.text();
    const data = JSON.parse(theme ? body.replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`) : body) as {
      accounts: Record<string, { responses: Record<string, { body: string }> }>;
      runs: { request: string; events: string }[];
    };
    for (const { responses } of Object.values(data.accounts)) {
      const mine = responses["GET /api/v1/me"];
      if (!mine) continue;
      for (const [of, body] of Object.entries(known)) responses[of] = { ...mine, body: JSON.stringify(body) };
      if (!me) continue;
      const was = JSON.parse(mine.body) as { user: { preferences?: object } };
      const user = (me.user ?? {}) as { preferences?: object };
      const preferences = { ...was.user.preferences, ...user.preferences };
      mine.body = JSON.stringify({ ...was, ...me, user: { ...was.user, ...user, preferences } });
    }
    const stream = events
      .map(([type, payload], i) => `id: ${i + 1}\nevent: ${type}\ndata: ${JSON.stringify({ payload })}\n\n`)
      .join("");
    for (const run of data.runs) run.events = stream;
    // The demo answers what it has heard before.
    data.runs[0]!.request = request;
    await route.fulfill({ response, json: data });
  });
}

/** Opens the demo, where every request goes as `events` say, and sends one. */
export async function ask(
  page: Page,
  ...how: [events: Event[], theme?: "dark" | "light", request?: string, me?: Record<string, unknown>]
) {
  await goesAs(page, ...how);
  const request = how[2] ?? REQUEST;
  await open(page);
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill(request);
  await page.getByRole("button", { name: "Send", exact: true }).click();
}

/**
 * What the server would say of the links and the sources of a request, by the end of the address asked for: the demo has
 * none. The pictures go on the network, as those of any page. `run` is what it says of the request itself, over what the demo
 * says.
 */
export async function said(page: Page, answers: Record<string, unknown>, asked: string[] = []) {
  await page.exposeFunction("wasAsked", (url: string) => void asked.push(url));
  await page.addInitScript((known) => {
    let fetch = window.fetch;
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      set: (answer: typeof window.fetch) => {
        fetch = async (input, init) => {
          const { url } = input instanceof Request ? input : new Request(input, init);
          const at = /\/runs\/[^/]+\/(link\?url=.+|sources)$/.exec(url)?.[1];
          if (!at) {
            const got = await answer(input, init);
            if (!known.run || !got.ok || !/\/runs\/[0-9a-f-]+$/.test(url)) return got;
            const run = await got.json();
            // Its limits are told alone, its details with all that it did.
            return Response.json(
              run.run ? { ...run, run: { ...run.run, ...known.run } } : { ...run, ...known.run },
            );
          }
          const what = at === "sources" ? at : decodeURIComponent(at.slice("link?url=".length));
          (window as unknown as { wasAsked: (url: string) => void }).wasAsked(what);
          const body = known[what];
          return body
            ? Response.json(body)
            : Response.json(
                { title: "Not found", status: 404, code: "not_found" },
                { status: 404, headers: { "content-type": "application/problem+json" } },
              );
        };
      },
    });
  }, answers);
}

/** What the page sends from now on: the demo answers in the page, nothing goes on the network. */
export async function sentFrom(page: Page) {
  await page.addInitScript(() => {
    const sent: unknown[] = [];
    let fetch = window.fetch;
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      set: (answer: typeof window.fetch) => {
        fetch = async (input, init) => {
          const request = input instanceof Request ? input.clone() : new Request(input, init);
          if (request.method === "POST" && request.url.endsWith("/api/v1/runs"))
            sent.push(await request.json());
          if (request.method === "POST" && request.url.endsWith("/retry"))
            Object.assign(window, {
              retried: ((window as unknown as { retried?: number }).retried ?? 0) + 1,
            });
          return answer(input, init);
        };
      },
    });
    Object.assign(window, { sent });
  });
  return () => page.evaluate(() => (window as unknown as { sent: unknown[] }).sent);
}
