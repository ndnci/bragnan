import { expect, it } from "vitest";
import en from "../../../../packages/i18n/messages/en.json";
import type { ServerWork } from "./api";
import { isSlow, kindKey, KINDS, roundDuration, shownWork } from "./serverWork";

const work = (w: Partial<ServerWork>): ServerWork => ({
  source: "job",
  id: w.kind ?? "x",
  kind: "files.scan",
  person_id: null,
  person: null,
  state: "running",
  stopping: false,
  since: "2026-12-22T10:00:00Z",
  expected_secs: 60,
  late: false,
  attempts: 1,
  max_attempts: 5,
  can_stop: true,
  ...w,
});

it("every kind of work has its name", () => {
  expect(Object.keys(en.work.kinds).sort()).toEqual(KINDS.map(kindKey).sort());
});

it("a request is slow past twice the usual, or ten minutes without a start", () => {
  const at = Date.parse("2026-12-22T10:00:00Z");
  const minutes = (n: number) => at + n * 60_000;
  const run = { status: "running", research: false, worked: 29 * 60, queuedAt: "2026-12-22T10:00:00Z" };
  // Asked yesterday, stopped, taken up again this morning: only what it worked counts.
  expect(isSlow(run, minutes(900))).toBe(false);
  expect(isSlow({ ...run, worked: 31 * 60 }, minutes(31))).toBe(true);
  expect(isSlow({ ...run, worked: 31 * 60, research: true }, minutes(31))).toBe(false);
  expect(isSlow({ ...run, status: "queued" }, minutes(9))).toBe(false);
  expect(isSlow({ ...run, status: "queued" }, minutes(11))).toBe(true);
  // Waiting for the person is nobody's fault.
  expect(isSlow({ ...run, status: "waiting_user", worked: 900 * 60 }, minutes(900))).toBe(false);
});

it("finds work by its name or whose it is, and puts what runs first", () => {
  const all = [
    work({ kind: "memory.embed", state: "waiting", since: "2026-12-22T09:00:00Z" }),
    work({ kind: "agent.run", person: "Ada", person_id: "ada", late: true }),
    work({ kind: "files.scan", person: "Grace", person_id: "grace" }),
  ];
  const none = { words: "", state: null, person: null, late: false } as const;
  const names: Record<string, string> = { "agent.run": "Request", "files.scan": "Virus check" };
  const kinds = (filter: Partial<Parameters<typeof shownWork>[1]>, by: "state" | "what" = "state") =>
    shownWork(all, { ...none, ...filter }, { by, descending: false }, (k) => names[k] ?? k).map(
      (w) => w.kind,
    );
  expect(kinds({})).toEqual(["agent.run", "files.scan", "memory.embed"]);
  expect(kinds({ words: "virus gra" })).toEqual(["files.scan"]);
  expect(kinds({ late: true })).toEqual(["agent.run"]);
  expect(kinds({ state: "waiting" })).toEqual(["memory.embed"]);
  expect(kinds({ person: "ada" })).toEqual(["agent.run"]);
});

it("says a usual time in its largest unit", () => {
  expect(roundDuration(45)).toEqual({ value: 45, unit: "second" });
  expect(roundDuration(900)).toEqual({ value: 15, unit: "minute" });
  expect(roundDuration(5400)).toEqual({ value: 1.5, unit: "hour" });
});
