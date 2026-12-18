import { afterEach, describe, expect, it } from "vitest";
import { answerConfirm, confirmAction, useConfirmStore } from "./confirm";

const pending = () => useConfirmStore.getState().pending;

describe("the confirmation window", () => {
  afterEach(() => answerConfirm(false));

  it("resolves true when the person confirms, and closes", async () => {
    const asked = confirmAction({ message: "Delete the rule?", confirmLabel: "Delete" });
    expect(pending()).toMatchObject({ message: "Delete the rule?", confirmLabel: "Delete", danger: true });
    answerConfirm(true);
    await expect(asked).resolves.toBe(true);
    expect(pending()).toBeNull();
  });

  it("resolves false when the person cancels or closes it", async () => {
    const asked = confirmAction("Empty the trash?");
    answerConfirm(false);
    await expect(asked).resolves.toBe(false);
    expect(pending()).toBeNull();
  });

  it("takes a plain sentence, red by default, and keeps a calm button when asked", async () => {
    void confirmAction("Stop this run?");
    expect(pending()).toMatchObject({ message: "Stop this run?", danger: true });
    expect(pending()?.confirmLabel).toBeUndefined();
    void confirmAction({ message: "Start copying?", danger: false });
    expect(pending()?.danger).toBe(false);
  });

  it("answers no to an earlier question replaced by a new one", async () => {
    const first = confirmAction("First?");
    const second = confirmAction("Second?");
    await expect(first).resolves.toBe(false);
    expect(pending()?.message).toBe("Second?");
    answerConfirm(true);
    await expect(second).resolves.toBe(true);
  });

  it("does nothing when nothing is asked", () => {
    expect(pending()).toBeNull();
    expect(() => answerConfirm(true)).not.toThrow();
    expect(pending()).toBeNull();
  });
});
