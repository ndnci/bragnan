// The past of the demo's account with history: fictional topics, people, documents and memories that
// speak of each other, so that the home screen and the memory map look lived in. About forty
// things: enough to show how they connect, few enough to read. The demo shows it in the visitor's
// language: each text is also in packages/i18n/messages/demo (fiction.test.ts checks).

type Kind = "person" | "project" | "topic" | "organization" | "place" | "event" | "thing";
type About = [name: string, kind: Kind];

/** A document: what a topic files, and what Files holds. */
export interface Note {
  title: string;
  text: string;
  /** The assistant wrote it. */
  written?: boolean;
}

interface Topic {
  title: string;
  kind: "project" | "topic";
  /** A document filed under it. */
  note?: Note;
  memories: [content: string, ...about: About[]][];
}

/**
 * What the assistant learned from its requests (ADR-0095): a skill it already corrected once, and one
 * still to read. The offline model learns nothing: `withLearned` (record.ts) puts them in the demo.
 */
export const LEARNED = {
  project: {
    name: "project-status",
    description: "When I ask where a project stands",
    before:
      "1. Read what is remembered about the project.\n2. List its open tasks.\n3. Say what is done, what is next and what is blocked, in five lines at most.",
    instructions:
      "1. Read what is remembered about the project.\n2. List its open tasks, the late ones first.\n3. Say what is done, what is next and what is blocked, in five lines at most.",
    reason: "The late tasks came last, and you asked for them twice.",
  },
  week: {
    name: "week-at-a-glance",
    description: "When I ask what is due this week",
    instructions:
      "1. List the tasks due in the next seven days.\n2. Group them by day, and put what is late on top.\n3. Propose one task to start with.",
  },
};

export const PEOPLE = [
  { name: "Sam Rivera", relationship: "friend" },
  { name: "Nora Blake", relationship: "sister" },
  { name: "Leo Grant", relationship: "neighbour" },
  { name: "Grace Moore", relationship: "Portuguese teacher" },
  { name: "Tom Fisher", relationship: "plumber" },
];

const SAM: About = ["Sam Rivera", "person"];
const NORA: About = ["Nora Blake", "person"];
const LEO: About = ["Leo Grant", "person"];
const GRACE: About = ["Grace Moore", "person"];
const TOM: About = ["Tom Fisher", "person"];
const LISBON: About = ["Lisbon", "place"];
const TERRACE: About = ["Terrace", "thing"];
const BEDS: About = ["Vegetable beds", "thing"];
const NURSERY: About = ["Riverside Nursery", "organization"];
const LIBRARY: About = ["Old Town Library", "place"];
const ROOF: About = ["Roof", "thing"];

export const TOPICS: Topic[] = [
  {
    title: "Trip to Lisbon",
    kind: "topic",
    note: {
      title: "Lisbon, day by day",
      text: "Monday: the old town on foot. Tuesday: the river and the tower. Wednesday: the palace in the hills, by train. Thursday: markets, then dinner with Sam.",
    },
    memories: [
      ["Travelling to Lisbon from 12 to 16 May, with Sam", LISBON, SAM],
      ["Hotel near Alfama, booked and paid", ["Alfama", "place"], LISBON],
      ["Wants to see the tile museum on the first afternoon", ["Tile museum", "place"], LISBON],
      ["Sam keeps the train tickets", SAM, ["Train tickets", "thing"]],
    ],
  },
  {
    title: "Garden renovation",
    kind: "project",
    note: {
      title: "Garden plan",
      text: "The terrace first, in stone. Then three raised beds along the south wall, and a hedge of native plants between the garden and the lane.",
    },
    memories: [
      ["The vegetable beds get sun from 10 am to 4 pm", BEDS],
      ["Budget for the garden: 3,000 euros, most of it for the terrace", TERRACE, ["Garden budget", "thing"]],
      ["Wants native plants that need little water, from Riverside Nursery", NURSERY, BEDS],
      ["Leo lends his tools and helps with the terrace", LEO, TERRACE],
    ],
  },
  {
    title: "House repairs",
    kind: "project",
    note: {
      title: "Three quotes for the roof",
      text: "The first is the cheapest but leaves the gutters out. The second includes them. The third can only start in autumn.",
    },
    memories: [
      ["Tom comes back for the kitchen tap, mornings only", TOM, ["Kitchen", "place"]],
      ["The roof must be done before October", ROOF],
      ["Leo had his roof redone last year and was happy with it", LEO, ROOF],
    ],
  },
  {
    title: "Learning Portuguese",
    kind: "topic",
    note: {
      title: "Words for the trip",
      text: "Greetings, numbers, ordering at a café, asking the way, buying a train ticket.",
    },
    memories: [
      ["Lesson with Grace every Wednesday at 18:30", GRACE, ["Wednesday lesson", "event"]],
      ["Learns Portuguese for the trip to Lisbon", LISBON, ["Portuguese", "topic"]],
      ["Grace lends books from the Old Town Library", GRACE, LIBRARY, ["Portuguese", "topic"]],
    ],
  },
  {
    title: "Reading club",
    kind: "topic",
    note: {
      title: "Books of the season",
      text: "A short novel set by the sea, an essay on walking, and the letters Nora suggested.",
    },
    memories: [
      ["The club meets at the Old Town Library on the first Thursday", LIBRARY, ["Club evening", "event"]],
      ["Nora chose the next book", NORA, ["Next book", "thing"]],
    ],
  },
  {
    title: "Nora's birthday",
    kind: "project",
    memories: [
      [
        "Nora's birthday dinner is at home, on the terrace if it is done",
        NORA,
        TERRACE,
        ["Birthday dinner", "event"],
      ],
      ["Sam brings the cake", SAM, ["Birthday dinner", "event"]],
      ["Nora would like a small lemon tree", NORA, NURSERY],
    ],
  },
];

/** A list the assistant wrote for the trip, in Files alone. */
export const PACKING: Note = {
  title: "Packing list",
  text: "The passport and the hotel booking. Good walking shoes. A light jacket for the evenings. The words for the trip, printed.",
  written: true,
};

const noteOf = (topic: string) => TOPICS.find((t) => t.title === topic)!.note!;

/** The folders of Files, and the documents in each (lived.ts). */
export const FOLDERS: { name: string; notes: Note[] }[] = [
  { name: "Trip to Lisbon", notes: [noteOf("Trip to Lisbon"), noteOf("Learning Portuguese"), PACKING] },
  { name: "Garden renovation", notes: [noteOf("Garden renovation")] },
  { name: "House repairs", notes: [noteOf("House repairs")] },
  { name: "Reading club", notes: [noteOf("Reading club")] },
];

/** What the person asked to be reminded of, in the inbox (lived.ts). */
export const REMINDERS = {
  library: "Take the books back to the library",
  cake: "Ask Sam about the cake",
};

/** What is true whatever the topic. */
export const ABOUT_ME = [
  "Prefers trains to planes for trips under eight hours",
  "Allergic to cats",
  "Likes short answers, with the reason behind them",
];

/** The tasks: title, status, priority, and the days until each is due. */
export const TASKS: [string, string, number, number | null][] = [
  ["Draft the garden plan", "in_progress", 3, 2],
  ["Book the train to Lisbon", "todo", 2, 5],
  ["Renew the passport", "todo", 4, 9],
  ["Compare three quotes for the roof", "todo", 2, 12],
  ["Call the plumber back", "todo", 1, 1],
  ["Sort last year's receipts", "in_progress", 1, null],
  ["Order seeds for spring", "done", 0, -3],
  ["Pay the electricity bill", "done", 2, -1],
];

export const CARD = "Shopping card";
