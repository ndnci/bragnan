import { describe, expect, it } from "vitest";
import { backupTime, changesOf } from "./backups";

describe("what going back did", () => {
  it("counts what a person knows, not what follows it", () => {
    expect(
      changesOf({
        conversations: { back: 1, changed: 0, removed: 2 },
        messages: { back: 40, changed: 0, removed: 12 },
        files: { back: 0, changed: 3, removed: 0 },
      }),
    ).toEqual({ back: 1, changed: 3, removed: 2 });
  });

  it("is nothing when nothing had changed", () => {
    expect(changesOf({})).toEqual({ back: 0, changed: 0, removed: 0 });
  });
});

it("a backup of the instance says when it was made in the name of its file", () => {
  expect(backupTime("bragnan-20270110T031500Z.tar")).toBe("2027-01-10T03:15:00Z");
  expect(backupTime("bragnan-20270110T031500Z.tar.age")).toBe("2027-01-10T03:15:00Z");
});
