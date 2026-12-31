/**
 * What an answer shows besides text (ADR-0093): a fenced block named `view:<name>` whose body is
 * JSON. One file says what each can hold, `contracts/answer-views.json`; the assistant is told from
 * it, the server checks with it, and each client draws what it describes with its own components.
 * A block that does not fit is shown as it was written: an answer never breaks for its looks.
 */
import contract from "../../../contracts/answer-views.json";
import { valueOf, type Scope } from "./formula";
import type { Block } from "./markdown";
import type { Measure } from "./measure";

export type { Measure } from "./measure";

/** A number, or a formula that gives one (`= price * people`). */
export type Amount = number | string;
export type Tone = "info" | "good" | "warning" | "danger" | "neutral";
export type StepStatus = "done" | "now" | "todo";
export type Cell = string | number | boolean | null;

interface Titled {
  title?: string;
}

export interface TableColumn extends Measure {
  label: string;
  type?: "text" | "number" | "date" | "bar" | "badge";
}
export interface TableView extends Titled {
  columns: TableColumn[];
  rows: Cell[][];
  total?: boolean;
}
export type ChartType =
  "line" | "area" | "bar" | "stacked" | "pie" | "donut" | "scatter" | "radar" | "heatmap" | "funnel";
export interface ChartSeries {
  name?: string;
  values?: (Amount | null)[];
  points?: [number, number][];
  formula?: string;
}
export interface ChartView extends Titled, Measure {
  type: ChartType;
  labels?: (string | number)[];
  series: ChartSeries[];
  x?: { label?: string; from?: number; to?: number; steps?: number };
  y?: { label?: string };
}
export interface Stat extends Measure {
  label: string;
  value: Amount;
  change?: Amount;
  change_unit?: string;
  better?: "up" | "down";
  trend?: number[];
  note?: string;
}
export interface StatsView extends Titled {
  items: Stat[];
}
export interface ProgressItem extends Measure {
  label: string;
  value: Amount;
  max?: Amount;
  tone?: Tone;
}
export interface ProgressView extends Titled {
  style?: "bars" | "rings" | "gauge";
  items: ProgressItem[];
}
export interface StepsView extends Titled {
  items: { title: string; text?: string; status?: StepStatus }[];
}
export interface TimelineView extends Titled {
  items: { title: string; when?: string; text?: string }[];
}
export interface TabsView {
  items: { title: string; text: string }[];
}
export interface AccordionView {
  items: { title: string; text: string; open?: boolean }[];
}
export interface CalloutView extends Titled {
  tone?: Tone;
  text: string;
}
export interface Fact {
  label: string;
  value: string;
}
/** How many of a thing: `- n +`, under a name formulas can use. */
export interface Quantity {
  name: string;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
}
/** What a button sends to an API the person connected; only the server reads where it goes (ADR-0138). */
export interface ApiCall {
  /** The name of the connection. */
  api: string;
  method?: string;
}
/** A button of a card: one of the four says what it does. */
export interface CardAction {
  label: string;
  /** Sent as the person's next message. */
  say?: string;
  url?: string;
  file?: string;
  call?: ApiCall;
}
export interface Card {
  title: string;
  text?: string;
  badge?: string;
  tone?: Tone;
  /** A picture of Files. */
  picture?: string;
  /** A picture of a page the assistant read: the server fetches it, never this device. */
  image?: string;
  link?: string;
  facts?: Fact[];
  quantity?: Quantity;
  actions?: CardAction[];
}
export type CardLayout = "list" | "grid" | "large";
export interface CardsView extends Titled {
  layout?: CardLayout;
  items: Card[];
  total?: { label?: string; value: Amount; unit?: string };
  /** What the button that sends the quantities says. */
  send?: string;
}
export interface DocumentView {
  title: string;
  text: string;
}
export interface FactsView extends Titled {
  items: Fact[];
}
export interface ChecklistView extends Titled {
  items: { text: string; done?: boolean }[];
}
export interface ProsConsView extends Titled {
  pros: string[];
  cons: string[];
}
export interface Branch {
  label: string;
  note?: string;
  items?: Branch[];
}
export interface TreeView extends Titled {
  items: Branch[];
}
export interface CalendarEvent {
  date: string;
  until?: string;
  title: string;
  time?: string;
  tone?: Tone;
}
export interface CalendarView extends Titled {
  month?: string;
  events: CalendarEvent[];
}
export interface BoardView extends Titled {
  columns: { title: string; items: { title: string; text?: string; badge?: string; tone?: Tone }[] }[];
}
export type NodeKind = "step" | "choice" | "start" | "end" | "data" | "person";
export interface DiagramView extends Titled {
  direction?: "down" | "right";
  nodes: { id: string; label: string; kind?: NodeKind }[];
  links: { from: string; to: string; label?: string }[];
}
export type Way = "walk" | "bike" | "car" | "transit";
export interface MapPoint {
  lat: number;
  lng: number;
  label: string;
  text?: string;
  address?: string;
  /** Out of five. */
  rating?: number;
  /** The page of the place. */
  link?: string;
}
export interface MapView extends Titled, Measure {
  points?: MapPoint[];
  /** The points in their order are stops, gone through this way. */
  way?: Way;
  countries?: { code: string; value?: number; label?: string }[];
}
export interface DiffView extends Titled {
  before: string;
  after: string;
}
export interface GalleryView extends Titled {
  /** `grid` when left out. */
  layout?: "grid" | "carousel";
  items: {
    file?: string;
    /** The address of a picture of a page, as a tool gave it: only the server asks for it. */
    image?: string;
    caption?: string;
    /** The page it comes from. */
    link?: string;
  }[];
}
/** A video or a sound of another platform: `playerOf` says whether it plays here (ADR-0180). */
export interface MediaView extends Titled {
  url: string;
  text?: string;
  /** Its picture on a page the assistant read: the server fetches it, never this device. */
  image?: string;
}
export type Shape = "box" | "sphere" | "cylinder" | "capsule" | "cone" | "plane";
export interface SceneBody {
  shape: Shape;
  size: number[];
  /** Its centre, in metres, z up. */
  at?: number[];
  /** A quaternion: w, x, y, z. */
  turn?: number[];
  /** Where it is at each frame: x, y, z, then w, x, y, z when it turns. */
  path?: number[][];
  color?: string;
  label?: string;
}
export interface SceneView extends Titled {
  file?: string;
  fps?: number;
  bodies?: SceneBody[];
}
export interface SourcesView {
  items: { title: string; url: string; about?: string }[];
}
export interface ColorsView extends Titled {
  items: { color: string; label?: string }[];
}
export interface ControlInput {
  name: string;
  label: string;
  type: "slider" | "number" | "switch" | "select";
  value: number | boolean;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  options?: { label: string; value: number }[];
}
export interface ControlsView extends Titled {
  inputs: ControlInput[];
}
export interface FormField {
  /** What the calls of the form's buttons name its value by. */
  name?: string;
  label: string;
  type: "text" | "long" | "number" | "select" | "radio" | "many" | "switch" | "date" | "rating";
  options?: string[];
  /** The option the assistant advises. */
  recommended?: string;
  /** An answer in the person's own words is offered beside the options. */
  other?: boolean;
  required?: boolean;
  hint?: string;
}
export interface FormView extends Titled {
  text?: string;
  submit?: string;
  /** Its buttons, instead of `submit`; one without a call sends the answers to the assistant. */
  actions?: { label: string; call?: ApiCall }[];
  fields: FormField[];
}
export interface ChoicesView {
  question: string;
  many?: boolean;
  options: ChoiceOption[];
  /** An answer in the person's own words is offered beside the options. */
  other?: boolean;
}
export interface ChoiceOption {
  label: string;
  about?: string;
  recommended?: boolean;
  /** What it needs from the person, filled in once it is pressed and before it is sent. */
  asks?: FormField[];
}
export interface QuizView extends Titled {
  questions: { question: string; options: string[]; answer: number; why?: string }[];
}
/** What can be proposed under an answer (ADR-0230): the person's click does it, never the assistant. */
export type AdviceWay = "think" | "compare" | "research" | "automate" | "check" | "goal";
export interface AdviceView {
  way: AdviceWay;
  why: string;
}

export interface Views {
  table: TableView;
  chart: ChartView;
  stats: StatsView;
  progress: ProgressView;
  steps: StepsView;
  timeline: TimelineView;
  tabs: TabsView;
  accordion: AccordionView;
  callout: CalloutView;
  cards: CardsView;
  document: DocumentView;
  facts: FactsView;
  checklist: ChecklistView;
  proscons: ProsConsView;
  tree: TreeView;
  calendar: CalendarView;
  board: BoardView;
  diagram: DiagramView;
  map: MapView;
  diff: DiffView;
  gallery: GalleryView;
  media: MediaView;
  scene: SceneView;
  sources: SourcesView;
  colors: ColorsView;
  controls: ControlsView;
  form: FormView;
  choices: ChoicesView;
  quiz: QuizView;
  advice: AdviceView;
}
export type ViewName = keyof Views;
/** A view read from an answer, with what it holds. */
export type View = { [N in ViewName]: { name: N; data: Views[N] } }[ViewName];

/** The part of JSON Schema the contract is written in. */
export interface Schema {
  $ref?: string;
  type?: string | string[];
  enum?: unknown[];
  required?: string[];
  /** Nothing but lists of what must be there: one of them is enough. */
  anyOf?: { required: string[] }[];
  properties?: Record<string, Schema>;
  items?: Schema;
  minItems?: number;
  maxItems?: number;
  maxLength?: number;
  minimum?: number;
  maximum?: number;
  pattern?: string;
  description?: string;
}
const defs = contract.$defs as unknown as Record<string, Schema>;
export const viewContract = contract.views as unknown as Record<
  ViewName,
  { about: string; schema: Schema; example: unknown }
>;
export const viewNames = Object.keys(viewContract) as ViewName[];

const typeOf = (value: unknown) =>
  value === null
    ? "null"
    : Array.isArray(value)
      ? "array"
      : typeof value === "object"
        ? "object"
        : typeof value;

/** Where `value` does not fit, in a few words for whoever wrote it, or null when it does. */
export function misfit(schema: Schema, value: unknown, path = "", depth = 0): string | null {
  const at = path || "the view";
  if (depth > 60) return `${at} is too deep`;
  if (schema.$ref) return misfit(defs[schema.$ref.replace("#/$defs/", "")]!, value, path, depth + 1);
  const type = typeOf(value);
  if (schema.type) {
    const allowed = [schema.type].flat();
    const whole = type === "number" && Number.isInteger(value) && allowed.includes("integer");
    if (!whole && !allowed.includes(type)) return `${at} must be ${allowed.join(" or ")}`;
  }
  if (schema.enum && !schema.enum.includes(value)) return `${at} must be one of ${schema.enum.join(", ")}`;
  if (typeof value === "number") {
    if (schema.minimum !== undefined && value < schema.minimum) return `${at} is under ${schema.minimum}`;
    if (schema.maximum !== undefined && value > schema.maximum) return `${at} is over ${schema.maximum}`;
  }
  if (typeof value === "string") {
    if (schema.maxLength !== undefined && value.length > schema.maxLength) return `${at} is too long`;
    if (schema.pattern && !new RegExp(schema.pattern).test(value)) return `${at} is not written as expected`;
  }
  if (Array.isArray(value)) {
    if (value.length < (schema.minItems ?? 0)) return `${at} needs ${schema.minItems} or more`;
    if (value.length > (schema.maxItems ?? Infinity)) return `${at} has more than ${schema.maxItems}`;
    if (schema.items)
      for (const [i, item] of value.entries()) {
        const wrong = misfit(schema.items, item, `${path}[${i}]`, depth + 1);
        if (wrong) return wrong;
      }
  } else if (type === "object") {
    const given = value as Record<string, unknown>;
    for (const key of schema.required ?? [])
      if (given[key] === undefined || given[key] === null) return `${at} has no ${key}`;
    const there = (key: string) => given[key] !== undefined && given[key] !== null;
    if (schema.anyOf && !schema.anyOf.some((way) => way.required.every(there)))
      return `${at} needs ${schema.anyOf.map((way) => way.required.join(" and ")).join(" or ")}`;
    for (const [key, inner] of Object.entries(schema.properties ?? {})) {
      // Written as null, a thing that may be left out is left out.
      if (given[key] === undefined || given[key] === null) continue;
      const wrong = misfit(inner, given[key], path ? `${path}.${key}` : key, depth + 1);
      if (wrong) return wrong;
    }
  }
  return null;
}

/**
 * Without what says nothing: nulls (the rows of a table keep theirs, an empty cell), and a word that is
 * not in its list where nothing had to be said (a `kind` of box nobody knows is a plain box).
 */
function settled(schema: Schema | undefined, value: unknown): unknown {
  const of = schema?.$ref ? defs[schema.$ref.replace("#/$defs/", "")] : schema;
  if (Array.isArray(value)) return value.map((item) => settled(of?.items, item));
  if (typeof value !== "object" || value === null) return value;
  const said = ([key, v]: [string, unknown]) => {
    const known = of?.properties?.[key]?.enum;
    return v !== null && (!known || known.includes(v) || of?.required?.includes(key));
  };
  return Object.fromEntries(
    Object.entries(value)
      .filter(said)
      .map(([key, v]) => [key, settled(of?.properties?.[key], v)]),
  );
}

export type ReadView =
  | { state: "ready"; view: View }
  /** Still being written. */
  | { state: "writing"; name: ViewName }
  /** Its data comes from an API: the server has it (ADR-0138). */
  | { state: "live"; name: ViewName; title?: string; api: string }
  /** Not one we know, or it does not fit: to show as it was written. */
  | { state: "unknown" };

/** The view a block of code is, when it is one; null for plain code. */
export function readView(block: Extract<Block, { kind: "code" }>): ReadView | null {
  if (!block.lang.startsWith("view:")) return null;
  const name = block.lang.slice("view:".length) as ViewName;
  if (!Object.hasOwn(viewContract, name)) return { state: "unknown" };
  if (!block.closed) return { state: "writing", name };
  try {
    const written: unknown = JSON.parse(block.text);
    const live = liveView(name, written);
    if (live) return live;
    const view = viewOf(name, written);
    return view ? { state: "ready", view } : { state: "unknown" };
  } catch {
    return { state: "unknown" };
  }
}

/** The view that `data` is, when it is one of that name. */
export function viewOf(name: ViewName, data: unknown): View | null {
  const said = settled(viewContract[name].schema, data);
  return misfit(viewContract[name].schema, said) ? null : ({ name, data: said } as View);
}

function liveView(name: ViewName, written: unknown): ReadView | null {
  if (typeOf(written) !== "object") return null;
  const { source, title } = written as { source?: { api: string }; title?: unknown };
  if (typeOf(source) !== "object") return null;
  if (!contract.live.views.includes(name) || misfit(defs.source!, source)) return { state: "unknown" };
  return { state: "live", name, api: source!.api, ...(typeof title === "string" && { title }) };
}

/** The values its controls start with, for the formulas of the whole answer. */
export function startingScope(blocks: readonly Block[]): Scope {
  const scope: Record<string, number> = {};
  for (const block of blocks) {
    const read = block.kind === "code" ? readView(block) : null;
    if (read?.state !== "ready") continue;
    if (read.view.name === "controls")
      for (const input of read.view.data.inputs) scope[input.name] ??= Number(input.value);
    if (read.view.name === "cards")
      for (const { quantity } of read.view.data.items) if (quantity) scope[quantity.name] ??= quantity.value;
  }
  return scope;
}

/** The bounds of a quantity: never under zero, and always a way up. */
export function quantityLimits({ value, min = 0, max, step }: Quantity) {
  const least = Math.max(0, min);
  const by = step && step > 0 ? step : 1;
  return { min: least, max: Math.max(max ?? Math.max(99, value), least), step: by };
}

/** One press on - or +, kept within its bounds, without the dust of decimals (0.1 + 0.2). */
export function quantityAfter(quantity: Quantity, now: number, way: 1 | -1): number {
  const { min, max, step } = quantityLimits(quantity);
  return Math.min(max, Math.max(min, Math.round((now + way * step) * 1e6) / 1e6));
}

/** What was chosen as the next message, a line each; null when nothing is. */
export function quantitiesAsMessage(
  { title, items, total }: CardsView,
  scope: Scope,
  write: (n: number, measure: Measure) => string,
  totalLabel: string,
): string | null {
  const lines = items.flatMap(({ title: name, quantity }) => {
    const n = quantity ? (scope[quantity.name] ?? quantity.value) : 0;
    if (!quantity || n <= 0) return [];
    return [quantity.unit ? `- ${name}: ${write(n, quantity)}` : `- ${write(n, {})} × ${name}`];
  });
  if (!lines.length) return null;
  const sum = total ? valueOf(total.value, scope) : null;
  return [
    ...(title ? [title] : []),
    ...lines,
    ...(total && sum !== null ? [`${total.label ?? totalLabel}: ${write(sum, total)}`] : []),
  ].join("\n");
}

/** A series of a chart as points, its formulas computed; at most as many as a screen can show. */
export function chartPoints(chart: ChartView, series: ChartSeries, scope: Scope): [number, number | null][] {
  if (series.points) return series.points;
  if (series.values) return series.values.map((v, i) => [i, valueOf(v, scope)]);
  if (!series.formula) return [];
  if (chart.labels)
    return chart.labels.map((label, i) => [
      i,
      valueOf(series.formula, { ...scope, x: typeof label === "number" ? label : i }),
    ]);
  const { from = 0, to = 10, steps } = chart.x ?? {};
  const count = Math.min(200, Math.max(1, Math.trunc(steps ?? 20)));
  return Array.from({ length: count + 1 }, (_, i) => {
    const x = from + ((to - from) * i) / count;
    return [x, valueOf(series.formula, { ...scope, x })];
  });
}

/** What a person gave to a field of a form. */
export type FormValue = string | number | boolean | string[];

/** Up to this many options, they are all in view; a longer list opens when pressed. */
export const IN_VIEW = 6;

/** What the assistant advises comes first; the rest keeps its order. */
export const advisedFirst = <T extends { recommended?: boolean }>(options: readonly T[]): T[] => [
  ...options.filter((o) => o.recommended),
  ...options.filter((o) => !o.recommended),
];

/** The options of a field, once each, the advised one first. */
export const fieldOptions = (field: FormField): { label: string; recommended: boolean }[] =>
  advisedFirst(
    [...new Set(field.options ?? [])].map((label) => ({ label, recommended: label === field.recommended })),
  );

/** The answers of a form as the next message: what was asked, then what was said, a line each. */
export function answersAsMessage(
  title: string | undefined,
  answers: readonly (readonly [string, FormValue])[],
  said: { yes: string; no: string },
): string {
  const lines = answers.flatMap(([label, value]) => {
    const text =
      typeof value === "boolean"
        ? value
          ? said.yes
          : said.no
        : Array.isArray(value)
          ? value.join(", ")
          : String(value).trim();
    if (!text) return [];
    return [/[?:]$/.test(label.trim()) ? `${label.trim()} ${text}` : `${label.trim()}: ${text}`];
  });
  return [...(title ? [title] : []), ...lines].join("\n");
}

/** What the pressed answers of a question need. Each one is needed, unless the assistant says that it is not. */
export const askedBy = (options: readonly ChoiceOption[], picked: readonly string[]): FormField[] =>
  options
    .filter((o) => picked.includes(o.label))
    .flatMap((o) => o.asks ?? [])
    .map((f) => ({ ...f, required: f.required ?? true }));

/** Whether nothing was given for a field. */
export const unanswered = (value: FormValue | undefined): boolean =>
  value === undefined || (Array.isArray(value) ? value.length === 0 : String(value).trim() === "");

/** Whether a field that is needed is still empty: a switch says something as it is. */
export const lacking = (fields: readonly FormField[], values: Readonly<Record<number, FormValue>>): boolean =>
  fields.some((f, i) => f.required && f.type !== "switch" && unanswered(values[i]));

/** What was given for each field, by its label. */
export const givenFor = (
  fields: readonly FormField[],
  values: Readonly<Record<number, FormValue>>,
): [string, FormValue][] => fields.map((f, i) => [f.label, values[i] ?? (f.type === "switch" ? false : "")]);

/**
 * What a view says out loud: its words, a short list read as it is, and only the title of what has
 * to be seen (a chart, a map, a long table).
 */
export function spokenView(view: View): string[] {
  const title = "title" in view.data && view.data.title ? [view.data.title] : [];
  const line = (...parts: (string | number | undefined)[]) => parts.filter((p) => p !== undefined).join(", ");
  switch (view.name) {
    case "stats":
    case "facts":
      return [...title, ...view.data.items.map((i) => `${i.label}: ${i.value}`)];
    case "steps":
      return [...title, ...view.data.items.map((i) => line(i.title, i.text))];
    case "timeline":
      return [...title, ...view.data.items.map((i) => line(i.when, i.title, i.text))];
    case "tabs":
    case "accordion":
      return view.data.items.map((i) => i.title);
    case "callout":
      return [...title, view.data.text];
    case "cards":
      return [
        ...title,
        ...view.data.items.map((i) => line(i.quantity ? `${i.quantity.value} ${i.title}` : i.title, i.text)),
      ];
    case "checklist":
      return [...title, ...view.data.items.map((i) => i.text)];
    case "proscons":
      return [...title, ...view.data.pros, ...view.data.cons];
    case "choices":
      return [view.data.question, ...advisedFirst(view.data.options).map((o) => o.label)];
    case "form":
      return [...title, ...(view.data.text ? [view.data.text] : []), ...view.data.fields.map((f) => f.label)];
    case "quiz":
      return [...title, ...view.data.questions.map((q) => q.question)];
    case "advice":
      return [view.data.why];
    default:
      return title;
  }
}

/** For `spokenText`: the words of a view, or null for plain code. */
export function spokenCode(block: Extract<Block, { kind: "code" }>): string[] | null {
  const read = readView(block);
  if (!read) return null;
  if (read.state === "live") return read.title ? [read.title] : [];
  return read.state === "ready" ? spokenView(read.view) : [];
}

/** The site of an address, as people say it. */
export const siteOf = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
};
