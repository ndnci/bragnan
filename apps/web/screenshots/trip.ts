// cspell:ignore Oceanário Graça Ourique Noor
import type { Page } from "@playwright/test";
import { BROWSER_NOW } from "./time";

// The conversation the pictures of the arrangements show (ADR-0156): fictional and the same each time, with a
// long answer, so that what each arrangement does with it is seen.
const id = (n: number) => `20000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const TOPIC = id(900);

const EXCHANGES: { question: string; answer: string }[] = [
  {
    question: "Where should we stay in Lisbon with two children?",
    answer:
      "Alfama is lovely but steep with a pushchair. **Belém** is flat, close to the river and the gardens, and the tram takes you to the centre in twenty minutes.\n\nIn your notes you wanted a kitchen and two bedrooms, so I looked at apartments first.",
  },
  {
    question: "What can we do on the rainy day?",
    answer:
      "Three things the children will like, all under a roof:\n\n- The **Oceanário**, two hours at least\n- The **Pavilion of Knowledge**, next door, where everything can be touched\n- The tram museum, small and quiet\n\nThe first two are in the same park, so one trip is enough.",
  },
  {
    question: "Plan the four days for us",
    answer:
      "## Four days in Lisbon\n\nThe days that ask for more walking come first, and the third one is easy to move if it rains.\n\n| Day | Morning | Afternoon |\n|---|---|---|\n| Thursday | Belém Tower and the river | Gardens, then pastries |\n| Friday | Tram 28 to Graça | Castle, before the heat goes |\n| Saturday | Oceanário | Pavilion of Knowledge |\n| Sunday | Market in Campo de Ourique | Train home at 16:40 |\n\n### To book now\n\n1. The Oceanário, cheaper online and without the queue\n2. The castle, for Friday at 15:00\n3. A table for four near the market on Sunday\n\nYour passport is still in your tasks, due before the trip. I raised its priority.",
  },
];
const TITLES = [
  ["Family trip to Lisbon", "unread"],
  ["The garden in spring", "done"],
  ["Invoices of the quarter", "running"],
  ["A present for Noor", "done"],
  ["Moving the blog", "done"],
] as const;

const at = (minutes: number) => new Date(BROWSER_NOW + (minutes - 9) * 60_000).toISOString();
const told = (name: string, payload: object) => `event: ${name}\ndata: ${JSON.stringify({ payload })}\n\n`;
const step = (n: number, tool: string, status: string) =>
  told("step.created", { step_id: id(500 + n), kind: "tool", tool, title: tool, status });

/** What the app reads of the conversation; `working`: the last request is under way. */
export async function tellTrip(page: Page, working: () => boolean = () => false) {
  const requests = EXCHANGES.map((e, i) => ({
    run_id: id(i + 1),
    conversation_id: id(800),
    question: e.question,
    status: "succeeded",
    created_at: at(i),
  }));
  await page.route("**/api/v1/runs/*/topic**", (route) =>
    route.fulfill({ json: { context_id: TOPIC, title: TITLES[0][0], requests, more: false } }),
  );
  await page.route(/\/api\/v1\/runs\/board(\?.*)?$/, async (route) => {
    const real = await (await route.fetch()).json();
    const cards = TITLES.map(([title, state], i) => ({
      id: i === 0 ? TOPIC : id(900 + i),
      context_id: i === 0 ? TOPIC : id(900 + i),
      title,
      run_id: i === 0 ? id(3) : id(100 + i),
      conversation_id: id(800 + i),
      question: i === 0 ? EXCHANGES[2]!.question : title,
      state,
      status: state === "running" ? "running" : "succeeded",
      steps: [],
      requests: i === 0 ? 3 : 1 + (i % 3),
      created_at: at(-60 * i),
      asked_at: at(-60 * i),
    }));
    return route.fulfill({ json: Array.isArray(real) ? cards : { ...real, cards } });
  });
  await page.route("**/api/v1/runs/board/stream**", (route) => route.abort());
  await page.route("**/api/v1/runs/20000000-*/events/stream**", (route) => {
    const n = Number(/8000-0*(\d+)\//.exec(route.request().url())![1]);
    const busy = working() && n === EXCHANGES.length;
    const steps = [step(1, "recall", "succeeded"), step(2, "web_search", busy ? "running" : "succeeded")];
    return route.fulfill({
      contentType: "text/event-stream",
      body: [
        "retry: 600000\n\n",
        told("run.status", { status: "running" }),
        ...steps,
        ...(busy
          ? []
          : [
              told("message.created", { role: "assistant", content: EXCHANGES[n - 1]?.answer ?? "" }),
              told("run.status", { status: "succeeded" }),
            ]),
      ].join(""),
    });
  });
  await page.route(/\/api\/v1\/runs\/20000000-[^/]+$/, (route) => {
    const run = route.request().url().split("/").pop()!;
    const n = Number(run.slice(-12));
    return route.fulfill({
      json: {
        id: run,
        question: EXCHANGES[n - 1]?.question ?? "",
        files: [],
        attachments: [],
        conversation_id: id(800),
        status: "succeeded",
      },
    });
  });
}

/** The address of its last request. */
export const TRIP = `/requests/${id(3)}`;
