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
      '## Four days in Lisbon\n\nThe days that ask for more walking come first, and the third one is easy to move if it rains.\n\n```view:stats\n{"items":[{"label":"Budget","value":1240,"unit":"EUR","change":-6,"change_unit":"%","better":"down"},{"label":"Walking a day","value":5.2,"unit":"km"},{"label":"Rain on Saturday","value":70,"unit":"%"}]}\n```\n\n| Day | Morning | Afternoon |\n|---|---|---|\n| Thursday | Belém Tower and the river | Gardens, then pastries |\n| Friday | Tram 28 to Graça | Castle, before the heat goes |\n| Saturday | Oceanário | Pavilion of Knowledge |\n| Sunday | Market in Campo de Ourique | Train home at 16:40 |\n\n```view:timeline\n{"title":"The first day","items":[{"when":"9:40","title":"Land in Lisbon","text":"Metro, then tram 15 to Belém."},{"when":"12:30","title":"Lunch by the river"},{"when":"14:00","title":"Belém Tower","text":"The queue is short after two."},{"when":"17:00","title":"Pastries, then the gardens"}]}\n```\n\n### To book now\n\n1. The Oceanário, cheaper online and without the queue\n2. The castle, for Friday at 15:00\n3. A table for four near the market on Sunday\n\nYour passport is still in your tasks, due before the trip. I raised its priority.',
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
const told = (name: string, payload: object, minute = 7) =>
  `event: ${name}\ndata: ${JSON.stringify({ created_at: at(minute), payload })}\n\n`;
const step = (n: number, tool: string, title: string, summary?: string) =>
  told("step.created", { step_id: id(500 + n), kind: "tool", tool, title, status: "running" }) +
  (summary ? told("step.updated", { step_id: id(500 + n), status: "succeeded", summary }) : "");
const aloud = (kind: "said" | "thought", text: string) => told("run.aloud", { kind, text });

/**
 * Where the last request is: it thinks, it works with two helpers, it writes its answer, it waits for the person, or its
 * answer is there. The others are over.
 */
export type Moment = "thinking" | "working" | "writing" | "asking" | "done";

const THOUGHT =
  "They travel with two children, so no day should have two long walks. Saturday looks wet: what is under a roof goes there. I should check the opening hours before I promise anything.";
/** What it did before its answer. */
const DONE = [
  step(1, "recall", "Search memory", "Two children, a kitchen, no steep streets"),
  step(2, "calendar_list_events", "Read the calendar", "Free from Thursday to Sunday"),
  aloud("said", "You are free all four days. I look at the weather and the opening hours."),
  step(3, "web_search", "Search the web", "9 pages about Lisbon with children"),
];

function story(moment: Moment, answer: string): string[] {
  const begun = [
    told("run.status", { status: "running" }, 6),
    aloud("thought", THOUGHT),
    told("plan.updated", {
      steps: [
        { title: "Know who travels", status: "done" },
        { title: "Check hours and weather", status: moment === "done" ? "done" : "in_progress" },
        { title: "Write the four days", status: moment === "done" ? "done" : "pending" },
      ],
    }),
  ];
  switch (moment) {
    case "thinking":
      return [
        told("run.status", { status: "running" }, 6),
        `event: thought.delta\ndata: ${JSON.stringify({ text: THOUGHT })}\n\n`,
      ];
    case "working":
      return [...begun, ...DONE, step(4, "browser_open", "Open oceanario.pt")];
    case "writing":
      return [
        ...begun,
        ...DONE,
        step(4, "browser_open", "Open oceanario.pt", "Open every day until 20:00"),
        `event: message.delta\ndata: ${JSON.stringify({ text: answer.slice(0, answer.indexOf("| Friday")).trimEnd() })}\n\n`,
      ];
    case "asking":
      return [
        ...begun,
        ...DONE,
        told("approval.requested", {
          approval_id: id(600),
          tool: "calendar_create_event",
          title: "Create an event",
          risk: "sensitive",
          summary: "Oceanário, Saturday from 10:00 to 12:30, with the two children",
        }),
        told("run.status", { status: "waiting_user" }),
      ];
    case "done":
      return [
        ...begun,
        ...DONE,
        step(4, "browser_open", "Open oceanario.pt", "Open every day until 20:00"),
        told("message.created", { role: "assistant", content: answer }),
        told("run.status", { status: "succeeded" }),
      ];
  }
}

const HELPERS = [
  ["Opening hours and prices of the four places", "browser_open"],
  ["Trams and trains with a pushchair", "web_search"],
] as const;

/** What the app reads of the conversation, with its last request at `moment`. */
export async function tellTrip(page: Page, moment: () => Moment = () => "done") {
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
    const last = n === EXCHANGES.length;
    return route.fulfill({
      contentType: "text/event-stream",
      body: ["retry: 600000\n\n", ...story(last ? moment() : "done", EXCHANGES[n - 1]?.answer ?? "")].join(
        "",
      ),
    });
  });
  await page.route("**/api/v1/runs/20000000-*/helpers**", (route) => {
    const now = moment() === "working" && route.request().url().includes(id(EXCHANGES.length));
    const helpers = now
      ? HELPERS.map(([goal, tool], i) => ({
          id: id(700 + i),
          number: i + 1,
          goal,
          doing: null,
          tool,
          status: "running",
          actions: 3 - i,
          tokens: 4200,
          context_tokens: 3100,
          cost_micros: 800,
          elapsed_ms: 21_000,
          created_at: at(7),
          finished_at: null,
          cancel_requested: false,
          error_message: null,
          model: null,
        }))
      : [];
    const all = helpers.length;
    return route.fulfill({
      json: {
        found: all,
        helpers,
        totals: {
          all,
          working: all,
          waiting: 0,
          done: 0,
          failed: 0,
          tokens: 8400 * +now,
          cost_micros: 1600 * +now,
        },
      },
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
