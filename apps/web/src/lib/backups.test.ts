import { expect, it } from "vitest";
import { backupTime } from "./backups";

it("a backup of the instance says when it was made in the name of its file", () => {
  expect(backupTime("bragnan-20270110T031500Z.tar")).toBe("2027-01-10T03:15:00Z");
  expect(backupTime("bragnan-20270110T031500Z.tar.age")).toBe("2027-01-10T03:15:00Z");
});
