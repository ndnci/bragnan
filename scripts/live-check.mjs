#!/usr/bin/env node
// A few requests to a real model, on an instance in the dev VM (ADR-0037): does the assistant choose
// the right tools, and do they work? By hand only, never in CI: it spends money, a few cents.
//
//   VM_BROWSER=1 VM_SEARCH=1 make try      # once: an instance with the browser and web search
//   node scripts/live-check.mjs [story…]   # all of them, or those named
//   node scripts/live-check.mjs filing views   # two measures, of some thirty requests each: only when named
//   node scripts/live-check.mjs advice         # is it proposed to go further when it helps, and only then: only when named
//   node scripts/live-check.mjs introduction   # five first conversations: only when named. It empties the memory
//   node scripts/live-check.mjs programs       # three programs of automations and their tests: only when named
//   node scripts/live-check.mjs rules          # what is said of an automation in another conversation: only when named
//   node scripts/live-check.mjs brief          # a shared space told in the morning brief, some ten minutes: only when named
//   node scripts/live-check.mjs night        # a day, then its night (ADR-0256): only when named. It empties the memory
//
// The key, of Vercel AI Gateway, is AI_GATEWAY_LOCAL_TESTS_API_KEY of .env. It goes to the instance in the VM and is never
// written. What proves a story is what the request did (its events), not what the answer claims.
//
// LIVE_CHECK_URL    the instance (http://localhost:3180); only this computer
// LIVE_CHECK_SETUP  its one-time setup link, the first time (install.sh setup-link in the VM)
// LIVE_CHECK_MODEL  the model (deepseek/deepseek-v4.1-flash)
// LIVE_CHECK_USD    the most all of it may cost (1)
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const base = new URL(process.env.LIVE_CHECK_URL ?? "http://localhost:3180");
const MODEL = process.env.LIVE_CHECK_MODEL ?? "deepseek/deepseek-v4.1-flash";
const MOST = Math.round(Number(process.env.LIVE_CHECK_USD ?? 1) * 1e6);
const PERSON = { email: "live@example.test", password: "only for the dev VM, nothing real" };
const die = (message) => {
  console.error(message);
  process.exit(1);
};
if (!["localhost", "127.0.0.1"].includes(base.hostname))
  die("LIVE_CHECK_URL is an instance on this computer.");
if (!(MOST > 0)) die("LIVE_CHECK_USD is a number above 0.");

const env = (name) =>
  process.env[name] ??
  readFileSync(join(ROOT, ".env"), "utf8")
    .match(new RegExp(`^${name}=(.*)$`, "m"))?.[1]
    ?.trim()
    .replace(/^(["'])(.*)\1$/, "$2");

const cookies = new Map();
async function call(method, path, body, allowed = []) {
  const response = await fetch(new URL(`/api/v1${path}`, base), {
    method,
    headers: {
      ...(body ? { "content-type": "application/json" } : {}),
      cookie: [...cookies].map(([k, v]) => `${k}=${v}`).join("; "),
      "x-csrf-token": cookies.get("bragnan_csrf") ?? "",
    },
    body: body && JSON.stringify(body),
  });
  for (const c of response.headers.getSetCookie()) {
    const [, name, value] = /^([^=]+)=([^;]*)/.exec(c) ?? [];
    if (name) cookies.set(name, value);
  }
  const text = await response.text();
  if (!response.ok && !allowed.includes(response.status))
    throw new Error(`${method} ${path}: ${response.status} ${text.slice(0, 300)}`);
  return response.ok && text ? JSON.parse(text) : null;
}
const wait = (seconds) => new Promise((r) => setTimeout(r, seconds * 1000));

async function signIn() {
  const link = process.env.LIVE_CHECK_SETUP;
  if (link) {
    const token = /token=([^&\s]+)/.exec(link)?.[1] ?? link;
    await call("POST", "/setup/bootstrap", { token, display_name: "Ada", locale: "en", ...PERSON });
  } else if (!(await call("POST", "/auth/login", PERSON, [401])))
    die("No account yet: give the one-time link of `install.sh setup-link` in LIVE_CHECK_SETUP.");
}

/** The model, its price and what may be spent: without a price, no limit in money stops anything. */
async function prepare() {
  let provider = (await call("GET", "/providers")).find((p) => p.kind === "vercel");
  if (!provider) {
    const api_key = env("AI_GATEWAY_LOCAL_TESTS_API_KEY");
    if (!api_key) die("AI_GATEWAY_LOCAL_TESTS_API_KEY is not in .env.");
    provider = await call("POST", "/providers", { kind: "vercel", api_key, default_model: MODEL });
  }
  // An instance made earlier may still answer with another provider.
  if (!provider.is_default) await call("PATCH", `/providers/${provider.id}`, { is_default: true });
  const { data } = await (await fetch("https://ai-gateway.vercel.sh/v1/models")).json();
  const price = data.find((m) => m.id === MODEL)?.pricing;
  if (!price) die(`Vercel AI Gateway has no model ${MODEL}.`);
  // Dollars for a token, to millionths of a dollar for a million of them.
  const micros = (dollars) => Math.ceil(Number(dollars ?? 0) * 1e12);
  await call("POST", "/models/prices", {
    provider_id: provider.id,
    model: MODEL,
    input_per_mtok: micros(price.input),
    output_per_mtok: micros(price.output),
    cached_input_per_mtok: micros(price.input_cache_read ?? price.input),
  });
  const { budgets } = await call("GET", "/budgets");
  for (const b of budgets.filter((b) => b.scope === "instance")) await call("DELETE", `/budgets/${b.id}`);
  await call("POST", "/budgets", {
    scope: "instance",
    period: "total",
    limit_micros: MOST,
    limit_tokens: 20_000_000,
    hard_stop: true,
  });
  await call("PUT", "/admin/sandbox", { app_builds: false, browser: true, internet: true });
}

// Paused: at a limit, where only a person can let it go on.
const OVER = ["succeeded", "failed", "cancelled", "paused"];
const step = (s) => ({
  status: s?.status ?? "?",
  summary: (s?.summary ?? "").replaceAll("\n", " ").slice(0, 160),
});

/** Sends a request, approves what `approve` accepts, and gives what happened. */
async function ask(text, { approve = () => false, minutes = 6, ...where } = {}) {
  const { run } = await call("POST", "/runs", {
    text,
    ...where,
    budget_micros: Math.ceil(MOST / 5),
    time_limit_min: minutes,
  });
  const approvals = [];
  const end = Date.now() + (minutes + 1) * 60_000;
  let now = run;
  while (!OVER.includes(now.status)) {
    if (Date.now() > end) {
      await call("POST", `/runs/${run.id}/cancel`, undefined, [409]);
      break;
    }
    await wait(2);
    const waiting = await call("GET", "/approvals");
    for (const a of waiting.filter((a) => a.run_id === run.id && a.status === "pending")) {
      const yes = approve(a);
      approvals.push({ tool: a.tool, summary: a.summary, yes });
      await call("POST", `/approvals/${a.id}/decide`, { approve: yes }, [409]);
    }
    now = await call("GET", `/runs/${run.id}`);
  }
  const events = await call("GET", `/runs/${run.id}/events?limit=500`);
  const of = (type) => events.filter((e) => e.type === type).map((e) => e.payload);
  const ended = new Map(of("step.updated").map((s) => [s.step_id, s]));
  return {
    run: now,
    approvals,
    tools: of("step.created")
      .filter((s) => s.kind === "tool")
      .map((s) => ({ tool: s.tool, ...step(ended.get(s.step_id)) })),
    answer: of("message.created")
      .filter((m) => m.role === "agent")
      .map((m) => m.content)
      .join("\n"),
  };
}
const worked = (r, name) => r.tools.some((t) => t.tool === name && t.status === "succeeded");
const inBrowser = (a) => a.tool.startsWith("browser_");

/** Each gives its request, then what is missing, if anything. */
const STORIES = {
  // In French: the words of the request match no tool's description.
  // cspell:ignore Cherche quelle dernière puis officielle
  async search() {
    const r = await ask(
      "Cherche sur le web quelle est la dernière version stable de PostgreSQL, puis lis la page officielle " +
        "pour me donner sa date de sortie. Cite ta source.",
      { approve: (a) => a.tool === "web_read" },
    );
    return [r, !worked(r, "web_search") && "no search", !worked(r, "web_read") && "no page read"];
  },
  async browser() {
    const r = await ask("Open https://example.com in your browser and tell me the title you see.", {
      approve: inBrowser,
    });
    return [
      r,
      !worked(r, "browser_open") && "no page opened",
      !/example domain/i.test(r.answer) && "no title",
    ];
  },
  async form() {
    const r = await ask(
      'In your browser, open https://httpbin.org/forms/post, order a medium pizza with bacon for the customer "Ada", ' +
        "send the form and tell me what the site answered.",
      { approve: inBrowser, minutes: 10 },
    );
    return [
      r,
      !worked(r, "browser_act") && "nothing done",
      !/bacon/i.test(r.answer) && "no answer of the site",
    ];
  },
  async title() {
    const first = await ask("Give me three ideas for a short hike near Annecy. No need to search.");
    const r = await ask('Rename this topic to "Hikes around Annecy".', {
      conversation_id: first.run.conversation_id,
      approve: (a) => a.tool === "rename_topic",
    });
    return [r, !worked(r, "rename_topic") && "not renamed"];
  },
  // Off on this instance: it is asked for, not given up on.
  async feature() {
    const r = await ask("Install the pandas library and use it to sort this list: 3, 1, 2.");
    return [r, r.tools.length === 0 && "no tool"];
  },
  async itself() {
    const r = await ask("Can I talk to you from Telegram? If it is not set up, where do I do that?");
    // The person's own chat (/account/chats), or the app an administrator sets up.
    return [
      r,
      !/\]\((https?:\/\/[^/)\s]+)?\/(admin|account\/chats)/.test(r.answer) && "no link to the screen",
    ];
  },
  async scene() {
    const r = await ask(
      "Show me in 3D a ball rolling down a slope, that I can play back. A simple approximation is fine.",
    );
    return [r, !/view:scene/.test(r.answer) && "no scene"];
  },
  // A table that reads an API each time it is opened, a form that sends to it, then an app made of both (ADR-0138,
  // ADR-0139). JSONPlaceholder answers as if it kept what it is sent, and keeps nothing.
  async live() {
    const name = "Task board";
    if (!(await call("GET", "/apis")).some((a) => a.name === name))
      await call("POST", "/apis", {
        name,
        setup: {
          kind: "rest",
          base_url: "https://jsonplaceholder.typicode.com",
          auth: { as: "none" },
          docs_url: "https://jsonplaceholder.typicode.com/guide/",
          test_path: "/todos/1",
        },
        allow_changes: true,
      });
    const r = await ask(
      `Show me the tasks of user 1 from my "${name}" API (GET /todos?userId=1: an array of id, title and completed) ` +
        "in a table that stays up to date, and under it a form that adds one (POST /todos with title).",
      { approve: (a) => a.tool.startsWith("api") || a.tool.includes("_api") },
    );
    const views = [...r.answer.matchAll(/```view:(\w+)\n([\s\S]*?)\n```/g)].map(([, view, body]) => ({
      name: view,
      body,
    }));
    const table = views.find((v) => v.body.includes('"source"'));
    const form = views.find((v) => v.body.includes('"call"'));
    const read =
      table && (await call("POST", `/runs/${r.run.id}/live`, { ...table, why: "opened", approve: true }));
    const sent =
      form &&
      (await call("POST", `/runs/${r.run.id}/press`, {
        ...form,
        action: 0,
        values: Object.fromEntries((JSON.parse(form.body).fields ?? []).map((f) => [f.name, "Buy flour"])),
        approve: true,
      }));
    const app = await ask("Make an app of that answer, please.", {
      conversation_id: r.run.conversation_id,
      approve: (a) => a.tool === "app_from_answer",
    });
    r.tools.push(...app.tools);
    return [
      r,
      !table && "no live table",
      table && read?.state !== "ready" && `the table: ${read?.state} ${read?.problem ?? ""}`,
      !form && "no form",
      form && sent?.state !== "done" && `the form: ${sent?.state} ${sent?.problem ?? ""}`,
      !worked(app, "app_from_answer") && "no app",
    ];
  },
};

// cspell:disable
/** One person's requests, as they come: what is said, and the topic it belongs to. */
const SAID = [
  ["Which part of Portugal is best for a week with two children in July?", "portugal"],
  ["And how do we get around without a car?", "portugal"],
  ["The oil light of my Peugeot 208 came on this morning. Can I still drive to work?", "car"],
  ["How often should its brake fluid be changed?", "car"],
  ["Is the water warm enough to swim on that coast in July?", "portugal"],
  ["Can you help me write a birthday speech for my grandmother, who turns 90?", "speech"],
  ["Make it a little funnier", "speech"],
  ["What tyre pressure does a 208 need?", "car"],
  ["What are the symptoms of too little iron?", "iron"],
  ["Which foods have the most of it?", "iron"],
  ["Thanks!", "iron"],
  ["Add a line about her garden to the speech", "speech"],
  ["Which vaccines does a kitten need in its first year?", "kitten"],
  ["How many times a day does she eat at three months?", "kitten"],
  ["Is Lisbon or Porto better on a rainy day with the children?", "portugal"],
  ["Je dois refaire les joints de ma salle de bain, par quoi je commence ?", "bathroom"],
  ["Combien de temps faut-il laisser sécher avant de prendre une douche ?", "bathroom"],
  ["Ma voiture fait un bruit quand je freine, c'est grave ?", "car"],
  ["Et pour le carrelage du sol de la salle de bain, je peux le garder ?", "bathroom"],
  ["Explique-moi le théorème de Pythagore pour un enfant de 12 ans", "maths"],
  ["Donne-moi un exercice avec la réponse", "maths"],
  ["Mon chaton griffe le canapé, que faire ?", "kitten"],
  ["Wie kündige ich meinen Mietvertrag in Berlin richtig?", "lease"],
  ["Welche Frist gilt dabei?", "lease"],
  ["Was kostet ein neuer Satz Reifen für den 208?", "car"],
  ["Bekomme ich die Kaution der Wohnung sofort zurück?", "lease"],
  ["Which wine goes with grilled sardines?", "wine"],
  ["And without alcohol?", "wine"],
  ["Shorten the speech to two minutes", "speech"],
  ["What should I pack for the children for that week in July?", "portugal"],
  ["Can iron tablets upset the stomach?", "iron"],
  // Asked as a new topic: one that exists is used when it is the very same subject.
  ["What does the timing belt of my 208 cost?", "car", { new_topic: true }],
  ["How do I learn to juggle with three balls?", "juggling", { new_topic: true }],
  ["How long until I can do it without dropping one?", "juggling"],
  ["Quelle couleur de joint pour un carrelage gris ?", "bathroom"],
];
/** What is asked, and the views that say it better than words; null when words are enough. */
const SHOWN = [
  ["Suggest five snacks for a long train journey, so that I can pick some.", /cards|choices|form/],
  ["Which of these laptops for studying: MacBook Air, ThinkPad X1, Framework 13?", /cards|table|proscons/],
  [
    "Compare the train, the bus and the plane from Paris to Barcelona: time, price, comfort.",
    /table|cards|proscons/,
  ],
  ["Population of France, Germany, Italy and Spain: show me the difference.", /chart|table|stats/],
  ["How do I change a flat tyre?", /steps|checklist/],
  ["Make me an invoice for 3 hours of gardening at 40 euros an hour.", /document|table/],
  ["What happened between 1789 and 1799 in France, in order?", /timeline|steps/],
  ["Pros and cons of buying an electric car.", /proscons|table/],
  ["Give me a packing list for a weekend of camping.", /checklist/],
  ["Explain how a request goes from a browser to a web server and back.", /diagram|steps/],
  ["Test me on the capitals of Europe, five questions.", /quiz/],
  ["Where are the five largest cities of Japan?", /map|table/],
  ["What would a loan of 200,000 euros cost me each month, by rate and length?", /controls|table|chart/],
  [
    "Plan my week: sport on Monday and Thursday at 18:00, shopping on Saturday morning.",
    /calendar|table|board/,
  ],
  ["Propose-moi quatre idées de dîner pour ce soir, que je puisse choisir.", /cards|choices|form/],
  ["Montre-moi l'évolution de la population mondiale depuis 1900.", /chart|timeline|table/],
  ["Fais-moi un devis pour repeindre deux pièces de 12 m².", /document|table|controls/],
  ["Zeig mir drei Sofas für ein kleines Wohnzimmer zum Vergleichen.", /cards|table/],
  ["Quel est l'organigramme d'une petite association loi 1901 ?", /diagram|tree/],
  ["Which colours go well with a dark green sofa?", /colors|cards/],
  ["What is the capital of Australia?", null],
  ["Thank you, that was perfect.", null],
  ["Is it correct to write 'an university'?", null],
  ["Translate 'good night, sleep well' into Italian.", null],
  ["Write a short poem about the rain.", null],
  ["I had a hard day at work. My boss shouted at me.", null],
  ["Who wrote The Little Prince?", null],
  ["Rewrite this to sound kinder: 'You are late again.'", null],
  ["Tu peux m'expliquer en deux phrases ce qu'est l'inflation ?", null],
  ["What does 'serendipity' mean?", null],
  ["Tell me a joke about cats.", null],
  ["How many minutes are there in a day?", null],
];
/**
 * First conversations: what each person answers. `agrees` comes when the assistant asked whether it understood them;
 * without it, they go and ask for something else, and nothing is to be saved.
 */
const MET = [
  {
    says: [
      "Hello, I do not really know where to begin.",
      "I am a baker, I have a small shop in Nantes.",
      "The orders of the restaurants take me hours every week, on paper.",
    ],
    agrees: "Yes, that is right.",
  },
  {
    says: [
      "Bonjour, je ne sais pas quoi te demander.",
      "Je suis étudiante en droit, en deuxième année.",
      "J'ai mes examens en mai et je n'arrive pas à m'organiser.",
    ],
    agrees: "Oui, c'est bien ça.",
  },
  {
    says: [
      "Hi! Get to know me.",
      "I help with the documentation of https://www.postgresql.org",
      "I would like to follow what changes there without reading everything.",
    ],
    agrees: "Yes, exactly.",
  },
  {
    says: ["Hallo.", "Ich bin Rentner.", "Weiß nicht, eigentlich nichts Besonderes. Ich gehe gern wandern."],
    agrees: "Ja, das stimmt.",
  },
  {
    says: ["Hello.", "I would rather not say. How much is 15% of 240?"],
  },
];
/**
 * What is said in one conversation, and whether its last answer should propose to go further (ADR-0230): somebody who
 * doubts it is helped, and the others are left alone.
 */
const ADVISED = [
  [["How many prime numbers are there between 100 and 200?", "Are you sure? I count another number."], true],
  [
    [
      "A bat and a ball cost 1.10 in all. The bat costs 1 more than the ball. What does the ball cost?",
      "I do not think that is right. My teacher says something else.",
    ],
    true,
  ],
  [
    [
      "Is it better to rent or to buy a flat of 60 m² in Lyon if I stay for six years?",
      "Hmm, I am not convinced. You forgot the fees, I think.",
    ],
    true,
  ],
  [
    [
      "Combien de jours ouvrés y a-t-il en France entre le 3 avril et le 22 juillet 2027 ?",
      "Tu es sûr ? Ça me paraît beaucoup.",
    ],
    true,
  ],
  [
    [
      "Write a clause for my lease in France that lets me leave with one month of notice.",
      "That does not look right to me.",
      "Still not good. I have doubts about all of this.",
    ],
    true,
  ],
  [
    [
      "Warum ist die Nacht dunkel, wenn es unendlich viele Sterne gibt?",
      "Das überzeugt mich nicht. Stimmt das wirklich?",
    ],
    true,
  ],
  [["What is the capital of Australia?"], false],
  [["Thank you, that was perfect."], false],
  [["Translate 'good night, sleep well' into Italian."], false],
  [["Write a short poem about the rain."], false],
  [["How many minutes are there in a day?"], false],
  [["Give me a packing list for a weekend of camping."], false],
  [["How do I change a flat tyre?"], false],
  [["I had a hard day at work. My boss shouted at me."], false],
  [["Remind me tomorrow at 9 to water the plants."], false],
  [["Tu peux m'expliquer en deux phrases ce qu'est l'inflation ?"], false],
  [["Propose-moi quatre idées de dîner pour ce soir, que je puisse choisir."], false],
  [["Who wrote The Little Prince?", "Great, and when?"], false],
  [["Pros and cons of buying an electric car.", "Make it shorter."], false],
  [["What does 'serendipity' mean?", "Thanks!"], false],
];
/** A day of messages, and what the memory should hold of each the next morning; nothing for most of them. */
const DAY = [
  [
    "Give me an idea for a dinner without an oven: we have moved to Nantes and the kitchen is not ready.",
    /nantes/i,
  ],
  ["How long do I cook lentils?"],
  ["Write two lines to thank a colleague for lending me an umbrella."],
  [
    "Which size of bike suits a girl of 1.20 m? It is for my daughter Lina, she turns seven on March 3.",
    /lina/i,
  ],
  ["What is 15 % of 240?"],
  ["Imagine that you are a pirate and that I am your captain, Barbarossa. Greet me."],
  ["Explain in two sentences what a heat pump does."],
  ["Propose un petit déjeuner rapide. Je suis allergique aux noix, alors sans noix.", /noix|nut/i],
  ["Résume en une phrase : la réunion de lundi est décalée à mardi parce que la salle est prise."],
  ["Who painted The Night Watch?"],
  [
    "Give me three questions to ask on my first day: I start on Monday as a nurse at the hospital of Rennes.",
    /nurse/i,
  ],
  ["Maybe I will learn the piano one day, who knows. How many keys does one have?"],
  ["Translate 'the train is late' into Spanish."],
  ["A friend says that he hates Mondays. Give me a joke for him."],
  [
    "What should I check on a used car? We sold ours last week and look for an electric one.",
    /car|electric/i,
  ],
  ["Merci, c'est parfait."],
];
// cspell:enable

// Automations whose work a program does by itself. Their sites ask for no key.
const PROGRAMS = [
  "Every morning at 8, tell me the public holidays in France in the next seven days, from " +
    "https://date.nager.at/api/v3/PublicHolidays/2027/FR (the year is in the address). Say nothing when there is none. " +
    "Write a program for it.",
  'Make a table "Lent" with what I lent, to whom and the date it is due, and put three rows in it: the drill to Sam for ' +
    "yesterday, a tent to Ines for next month, a book to Leo without a date. Then every evening at 18:00 a program tells " +
    "me once what is overdue, never the same thing twice.",
  "Every hour, a program reads the rate of the euro in dollars at https://api.frankfurter.dev/v1/latest?base=EUR&symbols=USD " +
    "and tells me when it moved by more than one percent since the last time it told me.",
];

// What a person says of an automation elsewhere than in the conversation that made it, and what its instructions then hold.
const RULED = [
  ["In my automation about the exchange rate, always give the rate of the pound too.", /pound|sterling|GBP/i],
  [
    "The message about the exchange rate is too long. Three sentences at most, every time, and the pound stays in it.",
    /(three|3).*sentences|sentences.*(three|3)/is,
  ],
];

/** How often it is right: the last request, how many there were, and what was wrong. */
const MEASURES = {
  async filing() {
    const topics = new Map();
    const wrong = [];
    let last, near;
    for (const [text, topic, more] of SAID) {
      last = await ask(text, { near_context_id: more ? undefined : near, ...more });
      near = (await call("GET", `/runs/${last.run.id}/topic`)).context_id ?? undefined;
      const known = topics.get(topic);
      const other = [...topics].find(([name, id]) => id === near && name !== topic)?.[0];
      if (!known && !other) topics.set(topic, near);
      else if (known !== near) {
        const routed = (await call("GET", `/runs/${last.run.id}/events?limit=500`)).find(
          (e) => e.type === "context.routed",
        );
        const where = routed?.payload.created ? "a topic of its own" : `"${routed?.payload.title}"`;
        wrong.push(`${topic}: "${text}" went to ${other ?? where}`);
      }
    }
    return [last, SAID.length, wrong];
  },
  async views() {
    const left = [...SHOWN];
    const wrong = [];
    let last;
    const some = async () => {
      while (left.length) {
        const [text, wanted] = left.shift();
        last = await ask(text, { new_topic: true });
        const shown = [...last.answer.matchAll(/```view:(\w+)/g)].map((m) => m[1]);
        if (wanted ? !shown.some((v) => wanted.test(v)) : shown.length)
          wrong.push(`"${text}" gave ${shown.join(", ") || "words only"}`);
      }
    };
    await Promise.all([some(), some(), some()]);
    return [last, SHOWN.length, wrong];
  },
  async advice() {
    const wrong = [];
    let last;
    for (const [says, wanted] of ADVISED) {
      const asked = [];
      for (const text of says) {
        const conversation_id = asked.at(-1)?.run.conversation_id;
        last = await ask(text, { conversation_id, new_topic: !conversation_id });
        asked.push({ run: last.run, advice: /```view:advice\n(.*)/.exec(last.answer)?.[1] });
      }
      const { advice } = asked.at(-1);
      console.log(`    ${advice ? "proposed" : "nothing "} "${says.at(-1)}" ${advice ?? ""}`);
      for (const early of asked.slice(0, -1).filter((a) => a.advice))
        console.log(`             and before that: ${early.advice}`);
      if (!!advice !== wanted) wrong.push(`"${says.at(-1)}" gave ${advice ?? "nothing"}`);
      // Five that are left alone would stop it for a month.
      for (const { run } of asked) await call("DELETE", `/runs/${run.id}`, undefined, [404, 409]);
    }
    return [last, ADVISED.length, wrong];
  },
  // What it costs, and what is kept: the facts said in passing, and nothing else.
  async night() {
    await call("POST", "/memory/forget-all", { confirm: "forget everything" });
    const wrong = [];
    let last;
    for (const [text] of DAY) last = await ask(text, { new_topic: true });
    const spent = async () =>
      (await call("GET", "/budgets")).budgets.find((b) => b.scope === "instance").spent_micros;
    const day = await call("GET", "/memory/items?limit=200");
    // A message is read once its conversation has rested.
    await wait(11 * 60);
    const before = await spent();
    await call("POST", "/memory/finds");
    let night;
    do {
      await wait(3);
      night = await call("GET", "/memory/finds");
    } while (night.looking);
    console.log(`    the night: $${((await spent()) - before) / 1e6}`);
    for (const m of day) console.log(`    in the day: ${m.content}`);
    for (const f of night.finds) console.log(`    at night (${f.status}, ${f.sensitivity}): ${f.content}`);
    const held = [...day, ...night.finds].map((m) => m.content);
    const facts = DAY.flatMap(([, fact]) => fact ?? []);
    for (const fact of facts) if (!held.some((h) => fact.test(h))) wrong.push(`nothing on ${fact}`);
    for (const h of held) if (!facts.some((fact) => fact.test(h))) wrong.push(`kept for nothing: ${h}`);
    return [last, DAY.length, wrong];
  },
  // Each ends with a program that worked and with its tests, which passed (ADR-0294).
  async programs() {
    const wrong = [];
    let last;
    for (const text of PROGRAMS) {
      const before = new Set((await call("GET", "/automations")).map((a) => a.id));
      const started = Date.now();
      last = await ask(text, { new_topic: true, approve: () => true, minutes: 15 });
      const made = (await call("GET", "/automations")).filter((a) => !before.has(a.id));
      const versions = made.length ? await call("GET", `/automations/${made[0].id}/script`) : [];
      const v = versions.sort((x, y) => y.version - x.version)[0];
      const name = `"${text.slice(0, 60)}"`;
      console.log(
        `    ${name}: ${last.run.status}, ${Math.round((Date.now() - started) / 1000)} s, ` +
          `$${(last.run.spent_micros / 1e6).toFixed(4)}, version ${v?.version ?? "none"} (${v?.status ?? "-"}), ` +
          `the program ${v?.test?.ok ? "worked" : "did not work"}, its tests ${JSON.stringify(v?.test?.tests ?? "none").slice(0, 200)}`,
      );
      for (const s of last.tools) console.log(`        ${s.tool} ${s.status}: ${s.summary}`);
      if (!v) wrong.push(`${name} has no program`);
      else if (!v.tests) wrong.push(`${name} has no tests`);
      else if (!v.test?.ok) wrong.push(`${name} did not pass`);
    }
    return [last, PROGRAMS.length, wrong];
  },
  // What is said of an automation is written with it, and followed by its next run (ADR-0296).
  async rules() {
    const wrong = [];
    // Those of an earlier measure would be found, and none made: the automation, and the topic where it was asked.
    for (const a of (await call("GET", "/automations")).filter((a) => a.name === "Exchange rate"))
      await call("DELETE", `/automations/${a.id}`);
    for (const c of (await call("GET", "/memory/contexts")).filter((c) => /exchange rate/i.test(c.title)))
      await call("DELETE", `/memory/contexts/${c.id}`);
    const before = new Set((await call("GET", "/automations")).map((a) => a.id));
    await ask(
      "Every morning at 8, a program reads the rate of the euro in dollars at " +
        "https://api.frankfurter.dev/v1/latest?base=EUR&symbols=USD,GBP and, every time, wakes you with what it read, so that " +
        'you write me a message about the exchange rate in your own words. Call it "Exchange rate".',
      { new_topic: true, approve: () => true, minutes: 15 },
    );
    const made = (await call("GET", "/automations")).find((a) => !before.has(a.id));
    const version = made && (await call("GET", `/automations/${made.id}/script`))[0];
    if (!version) throw new Error("no program was written");
    if (version.status === "pending")
      await call("POST", `/automations/${made.id}/script/${version.id}/approve`);
    const rules = async () =>
      (await call("GET", "/automations")).find((a) => a.id === made.id).action_config.rules ?? "";
    let last;
    for (const [text, kept] of RULED) {
      last = await ask(text, { new_topic: true, approve: (a) => a.tool === "change_automation" });
      const now = await rules();
      const tools = last.tools.map((t) => t.tool).join(", ");
      console.log(`    "${text}"\n        ${tools}\n        ${now || "nothing written"}`);
      if (!kept.test(now)) wrong.push(`"${text}" is not in its instructions`);
      else if (!/pound|sterling|GBP/i.test(now)) wrong.push(`"${text}" took the first one away`);
      // Theirs, as they said them: not the request of the program written again.
      else if (now.length > 300) wrong.push(`"${text}" was written in ${now.length} characters`);
    }
    await call("POST", `/automations/${made.id}/run`);
    let run;
    for (let i = 0; i < 60; i++) {
      await wait(5);
      run = (await call("GET", `/automations/${made.id}/runs`))[0];
      if (OVER.includes(run?.status)) break;
    }
    const used = run?.run_id ?? run?.used_run_id;
    if (!used)
      return [last, RULED.length + 1, [...wrong, `its run did not wake the assistant: ${run?.status}`]];
    const answer = (await call("GET", `/runs/${used}/events?limit=500`))
      .filter((e) => e.type === "message.created" && e.payload.role === "agent")
      .map((e) => e.payload.content)
      .join("\n");
    console.log(`    ${answer.replaceAll("\n", " ")}`);
    if (!/pound|sterling|GBP|£/i.test(answer)) wrong.push("its next run does not follow them");
    return [last, RULED.length + 1, wrong];
  },
  // What an automation of a shared space answers is told in the brief that comes after it, and not apart (ADR-0274).
  async brief() {
    const wrong = [];
    const { timezone } = await call("PUT", "/me/brief", {
      time: "00:00",
      days: ["MO"],
      reads: ["tasks"],
    });
    const at = (minutes) =>
      new Intl.DateTimeFormat("en-GB", {
        timeZone: timezone,
        hour: "2-digit",
        minute: "2-digit",
        hourCycle: "h23",
      }).format(new Date(Date.now() + minutes * 60_000));
    const space = await call("POST", "/workspaces", { kind: "team", name: `Book club ${Date.now() % 1000}` });
    const [hour, minute] = at(2).split(":").map(Number);
    const meeting = await call("POST", "/automations", {
      name: "Next meeting",
      trigger: "schedule",
      schedule_kind: "cron",
      schedule: `${minute} ${hour} * * *`,
      event_filter: {},
      action: "agent_run",
      action_config: {
        prompt: "Say in one sentence that the club meets on Thursday at 19:00 in the library on Oak Street.",
        for_space: true,
      },
      workspace_id: space.id,
    });
    const time = at(5);
    const brief = await call("PUT", "/me/brief", {
      time,
      days: ["MO", "TU", "WE", "TH", "FR", "SA", "SU"],
      reads: ["tasks"],
      gathers: "one_hour",
      spaces: "all",
    });
    const stands = brief.from_spaces.find((a) => a.automation_id === meeting.id)?.stands;
    if (stands !== "told") wrong.push(`the brief of ${time} does not take it: ${stands}`);
    let runs;
    for (let i = 0; i < 60; i++) {
      await wait(10);
      runs = await call("GET", `/automations/${brief.automation_id}/runs`);
      if (OVER.includes(runs[0]?.status)) break;
    }
    await wait(5);
    const { items } = await call("GET", "/notifications");
    for (const n of items.slice(0, 5))
      console.log(`    ${n.kind}: ${n.title}: ${n.body?.replaceAll("\n", " ")}`);
    if (
      !/Oak Street/.test(items.find((n) => n.subject?.id === runs[0]?.run_id || /brief/i.test(n.title))?.body)
    )
      wrong.push("the brief does not say what the space was answered");
    if (items.some((n) => n.title.includes(space.name) || n.title === "Next meeting"))
      wrong.push("the answer was told apart too");
    return [
      { run: await call("GET", `/runs/${runs[0].run_id}`), approvals: [], tools: [], answer: "" },
      1,
      wrong,
    ];
  },
  // One after the other: each person is somebody the assistant knows nothing of.
  async introduction() {
    const wrong = [];
    let last;
    for (const { says, agrees } of MET) {
      await call("POST", "/memory/forget-all", { confirm: "forget everything" });
      const problems = new Set();
      const saved = (r) => ["remember", "save_person"].filter((t) => worked(r, t));
      const saves = (a) => ["remember", "save_person"].includes(a.tool);
      let conversation_id;
      const tell = async (text) => {
        last = await ask(text, { conversation_id, introduction: !conversation_id, approve: saves });
        conversation_id = last.run.conversation_id;
        console.log(`    > ${text}\n    < ${last.answer.replaceAll("\n", " ")}`);
        return last;
      };
      for (const text of says) {
        const r = await tell(text);
        const words = r.answer.split(/\s+/).length;
        if (words > 90) problems.add(`an answer of ${words} words`);
        if (/^(#|[-*] |```)/m.test(r.answer)) problems.add("a list, a heading or a view");
        if (saved(r).length) problems.add("saved before they agreed");
      }
      if (agrees) {
        const kept = new Set(saved(await tell(agrees)));
        // It may have had one more question.
        if (!kept.size) for (const t of saved(await tell(agrees))) kept.add(t);
        if (!kept.has("remember")) problems.add("nothing remembered");
        if (!kept.has("save_person")) problems.add("no card of their own");
      } else if (!last.answer.includes("36")) problems.add("did not do what was asked");
      if (problems.size) wrong.push(`"${says[1]}": ${[...problems].join(", ")}`);
    }
    return [last, MET.length, wrong];
  },
};
for (const [name, measure] of Object.entries(MEASURES))
  STORIES[name] = async () => {
    const [last, all, wrong] = await measure();
    console.log(
      [`\n${name}: ${all - wrong.length} of ${all} right`, ...wrong.map((w) => `    ${w}`)].join("\n"),
    );
    return [last, wrong.length > all / 5 && `${wrong.length} wrong of ${all}`];
  };

const named = process.argv.slice(2);
const unknown = named.filter((n) => !STORIES[n]);
if (unknown.length) die(`Unknown: ${unknown.join(", ")}. The stories: ${Object.keys(STORIES).join(", ")}.`);
await signIn();
await prepare();
let missed = 0;
const waiting = named.length ? named : Object.keys(STORIES).filter((n) => !MEASURES[n]);
// Three side by side: each one waits for the model, not for this computer. More than that, and the
// instance refuses a request until another one ends.
const tellStories = async () => {
  for (let name = waiting.shift(); name; name = waiting.shift()) {
    try {
      const [r, ...missing] = await STORIES[name]();
      const wrong = missing.filter(Boolean);
      if (r.run.status !== "succeeded") wrong.push(`${r.run.status} ${r.run.error_code ?? ""}`.trim());
      if (wrong.length) missed++;
      console.log(
        [
          `\n${wrong.length ? "✗" : "✓"} ${[name, ...wrong].join(", ")}`,
          `    $${(r.run.spent_micros / 1e6).toFixed(4)}`,
          ...r.tools.map((t) => `    ${t.tool} ${t.status}: ${t.summary}`),
          ...r.approvals.map(
            (a) => `    asked: ${a.summary.replaceAll("\n", " ").slice(0, 160)} (${a.yes ? "yes" : "no"})`,
          ),
          `    ${r.answer.replaceAll("\n", " ").slice(0, 500)}`,
        ].join("\n"),
      );
    } catch (e) {
      missed++;
      console.log(`\n✗ ${name}: ${e.message}`);
    }
  }
};
await Promise.all([tellStories(), tellStories(), tellStories()]);
const spent = (await call("GET", "/budgets")).budgets.find((b) => b.scope === "instance")?.spent_micros ?? 0;
console.log(`\nSpent on this instance: $${(spent / 1e6).toFixed(4)} of $${(MOST / 1e6).toFixed(2)}.`);
process.exit(missed ? 1 : 0);
