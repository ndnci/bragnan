import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { CatchUp } from "./catchUp";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

it("shows what was written before once, when nothing more of it comes", () => {
  const show = vi.fn();
  const past = new CatchUp(show);
  for (let i = 0; i < 20; i++) {
    past.heard();
    vi.advanceTimersByTime(50);
  }
  expect(show).not.toHaveBeenCalled();
  vi.advanceTimersByTime(200);
  expect(show).toHaveBeenCalledOnce();
  expect(past.done).toBe(true);
  past.heard();
  past.end();
  vi.advanceTimersByTime(10_000);
  expect(show).toHaveBeenCalledOnce();
});

it("shows it at once when its end is read", () => {
  const show = vi.fn();
  const past = new CatchUp(show);
  past.heard();
  past.end();
  expect(show).toHaveBeenCalledOnce();
});

it("waits for the end when it will be said, however slow the network is", () => {
  const show = vi.fn();
  const past = new CatchUp(show);
  past.expect();
  for (let i = 0; i < 5; i++) {
    past.heard();
    vi.advanceTimersByTime(4_000);
  }
  expect(show).not.toHaveBeenCalled();
  past.end();
  expect(show).toHaveBeenCalledOnce();
});

it("does not wait without end for a server that is not heard any more", () => {
  const show = vi.fn();
  new CatchUp(show).expect();
  vi.advanceTimersByTime(10_000);
  expect(show).toHaveBeenCalledOnce();
});

it("does not wait without end for a server that says nothing", () => {
  const show = vi.fn();
  new CatchUp(show);
  vi.advanceTimersByTime(3_000);
  expect(show).toHaveBeenCalledOnce();
});

it("has nothing to catch up with for what was just asked, and says nothing once left", () => {
  const show = vi.fn();
  expect(new CatchUp(show, true).done).toBe(true);
  const left = new CatchUp(show);
  left.heard();
  left.stop();
  vi.advanceTimersByTime(10_000);
  expect(show).not.toHaveBeenCalled();
});
