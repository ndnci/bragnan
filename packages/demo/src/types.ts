/** One recorded answer of the demo instance. */
export interface Recorded {
  status: number;
  /** Content type, without parameters. */
  type: string;
  /** The body as text (JSON, or an event stream). */
  body: string;
}

/** A request recorded with the run it started, replayed when someone sends the same text. */
export interface RecordedRun {
  /** What was typed. */
  request: string;
  /** The `POST /api/v1/runs` answer (`CreatedRun`, as JSON text). */
  created: string;
  /** The run's event stream, as the API sent it once the run was over. */
  events: string;
}

export interface DemoAccount {
  /** Answers by `METHOD /path?sorted=query` (see `key`). */
  responses: Record<string, Recorded>;
}

export type AccountName = "fresh" | "lived";

/** What the recorder writes and the demo loads (`demo-data.json`). */
export interface DemoData {
  version: 1;
  /** When it was recorded (ISO 8601): dates are moved by the days since. */
  recordedAt: string;
  accounts: Record<AccountName, DemoAccount>;
  runs: RecordedRun[];
}

/** Something the page reacts to: a new language chosen in Settings, or a write it cannot show. */
export type DemoEvent = { kind: "locale"; locale: string } | { kind: "refused"; what: string };
