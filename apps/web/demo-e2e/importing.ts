// An import that waits and one that is done, with what Bragnan already does itself instead of an outside service (ADR-0239).
import { expect, type Page } from "@playwright/test";

export const ID = "0190a0de-0000-7000-8000-00000000a001";
const none = { pieces: 0, tokens_in: 0, tokens_out: 0 };

const proposals = [
  {
    id: "calendar",
    place: "calendar",
    title: "Keep your appointments in Bragnan's calendar",
    instead_of: "Google Calendar",
    what: "Your next appointments come here, and your briefing and your reminders use them. I copy them once you have connected the account.",
    note: {
      warning: true,
      text: "You will be asked to sign in to Google. Invitations keep going out from there.",
    },
    advised: true,
    state: "proposed",
  },
  {
    id: "tables",
    place: "tables",
    title: "Your reading list becomes a table",
    instead_of: "Notion",
    what: "The 42 books of your list, with their state and your marks, that you can sort, filter and ask about.",
    note: { warning: false, text: "The page in Notion stays as it is." },
    advised: true,
    state: "proposed",
  },
  {
    id: "search",
    place: "web_search",
    title: "Search the web without a key",
    instead_of: "Brave Search",
    what: "Bragnan has a search of its own, on your server.",
    note: null,
    advised: false,
    state: "proposed",
  },
];

export const waits = {
  id: ID,
  platform: "hermes",
  status: "previewed",
  file_name: "hermes.tar.gz",
  created_at: "2026-12-28T09:00:00Z",
  busy: false,
  steps: [],
  summary:
    "Hermes ran your mornings: a summary of the news, your appointments and a reading list kept in Notion.",
  digest: { status: "none", total: 0, done: 0, failed: 0, skipped: 0 },
  proposals,
  preview: {
    platform: "hermes",
    instructions: [{ path: "SOUL.md", layer: "instruction", instructions: true, chars: 1800 }],
    memory: [{ path: "memories/MEMORY.md", layer: "semantic", instructions: false, chars: 5400 }],
    skills: [],
    conversations: [],
    automations: [],
    programs: [],
    projects: [],
    secrets: [],
    logins: [],
    files: [],
    files_total: 0,
    files_bytes: 0,
    not_imported: [],
    digest: { documents: none, files: none, conversations: [] },
  },
};

const aside = { copies: 0, undone: 0, internal: 0, masked: 0, missing: 0 };
export const done = {
  ...waits,
  status: "done",
  finished_at: "2026-12-28T09:04:00Z",
  asked: { then: "Finish the work", proposals: ["calendar", "tables"] },
  proposals: [
    {
      ...proposals[0],
      state: "not_done",
      outcome: "The account is not connected yet: connect it, then tick this again.",
    },
    { ...proposals[1], state: "done", outcome: "The table Reading holds the 42 books." },
    proposals[2],
  ],
  report: {
    instructions: 1,
    memory_documents: 1,
    documents: 0,
    documents_known: 0,
    skills: [],
    conversations: 0,
    conversation_duplicates: 0,
    background: 0,
    messages: 0,
    aside,
    automations: 0,
    automations_by_hand: 0,
    automations_known: 0,
    programs: [],
    projects: 0,
    tasks: 0,
    tasks_known: 0,
    secrets: [],
    files_copied: 0,
    files_known: 0,
    files_bytes: 0,
    logins: [],
    not_imported: [],
    left_out: [],
  },
};

/** The import screen, with this import. What is sent about it is kept in `sent`. */
export async function openImport(page: Page, item: unknown, theme = "light") {
  const sent: { at: string; body: { proposals?: string[]; then?: string } }[] = [];
  await page.exposeFunction("wasSent", (at: string, body: string) => {
    sent.push({ at, body: JSON.parse(body) });
  });
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`),
    });
  });
  await page.addInitScript((known) => {
    sessionStorage.setItem("bragnan-demo-locale", "en");
    let fetch = window.fetch;
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      // The demo puts its own over the browser's: this one goes over the demo's.
      set: (answer: typeof window.fetch) => {
        fetch = async (input, init) => {
          const request = input instanceof Request ? input.clone() : new Request(input, init);
          const at = /\/api\/v1\/imports(\/[^?]*)?$/.exec(request.url);
          if (!at || at[1]?.startsWith("/remote")) return answer(input, init);
          if (request.method === "GET" && !at[1]) return Response.json([known]);
          if (request.method === "POST") {
            const tell = window as unknown as { wasSent: (at: string, body: string) => void };
            tell.wasSent(at[1] ?? "", await request.text());
            return Response.json(known);
          }
          return answer(input, init);
        };
      },
    });
  }, item);
  await page.goto("./account/import");
  await expect(page.getByTestId("import-better")).toBeVisible();
  return sent;
}
