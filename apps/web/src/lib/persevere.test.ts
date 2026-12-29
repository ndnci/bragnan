import { describe, expect, it, vi } from "vitest";
import { persevere } from "./persevere";

describe("persevere", () => {
  it("tries again after a failure, and stops at the first success", async () => {
    const load = vi.fn().mockRejectedValueOnce(new Error("lost")).mockResolvedValue("texts");
    await expect(persevere(load, [0, 0])).resolves.toBe("texts");
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("ends, with the reason, when it always fails", async () => {
    const load = vi.fn().mockRejectedValue(new Error("lost"));
    await expect(persevere(load, [0, 0])).rejects.toThrow("lost");
    expect(load).toHaveBeenCalledTimes(3);
  });
});
