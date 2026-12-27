import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it } from "vitest";
import { readAgain } from "./readAgain";

const key = ["server"];
const client = new QueryClient();
afterEach(() => client.clear());

/** A screen that reads the state for the first time, and the answers to give it, one for each reading. */
function firstReading() {
  const answers: ((state: string) => void)[] = [];
  const screen = new QueryObserver(client, {
    queryKey: key,
    queryFn: () => new Promise<string>((resolve) => answers.push(resolve)),
  });
  return { answers, screen, leave: screen.subscribe(() => {}) };
}

describe("what changed while it was first being read", () => {
  it("is read again, and the reading from before the change is left aside", async () => {
    const { answers, screen, leave } = firstReading();
    expect(answers).toHaveLength(1);
    const read = readAgain(client, key);
    await expect.poll(() => answers.length).toBe(2);
    answers[0]!("no job");
    answers[1]!("a job runs");
    await read;
    expect(screen.getCurrentResult().data).toBe("a job runs");
    leave();
  });

  it("is missed by invalidateQueries alone: the day it is not, readAgain can go", async () => {
    const { answers, screen, leave } = firstReading();
    const read = client.invalidateQueries({ queryKey: key });
    answers[0]!("no job");
    await read;
    expect(answers).toHaveLength(1);
    expect(screen.getCurrentResult().data).toBe("no job");
    leave();
  });
});
