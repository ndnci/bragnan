// @vitest-environment jsdom
import {
  act,
  createElement as h,
  useEffect,
  useLayoutEffect,
  useState,
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
} from "react";
import { hydrateRoot, type Root } from "react-dom/client";
import { renderToString } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { earlyScript, takeEarly } from "./early";

const sent = vi.fn();
function Form() {
  const [email, setEmail] = useState("");
  const [, again] = useState(0);
  // What every page does once it is there: it draws itself again.
  useEffect(() => {
    const soon = setTimeout(() => again(1), 0);
    return () => clearTimeout(soon);
  }, []);
  return h(
    "form",
    {
      onSubmit: (e: FormEvent) => {
        e.preventDefault();
        sent(email);
      },
    },
    h("input", {
      "aria-label": "Email",
      value: email,
      onChange: (e: ChangeEvent<HTMLInputElement>) => setEmail(e.target.value),
    }),
    h("textarea", { "aria-label": "Note", defaultValue: "as it was" }),
  );
}
function Page({ children }: { children?: ReactNode }) {
  useLayoutEffect(takeEarly, []);
  return children;
}
const page = h(Page, null, h(Form));

let root: Root | undefined;
const box = document.createElement("div");
const field = () => box.querySelector("input")!;
const answers = async () => {
  await act(async () => {
    root = hydrateRoot(box, page);
  });
  // The page is in place: then comes what waited.
  await act(() => new Promise<void>((done) => setTimeout(done, 20)));
};

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  sent.mockClear();
  document.body.append(box);
  box.innerHTML = renderToString(page);
  new Function(earlyScript)();
});
afterEach(() => act(() => root?.unmount()));

describe("what is done before the page answers", () => {
  it("keeps what was typed, and sends the form that was sent too early", async () => {
    field().value = "byron@example.test";
    box.querySelector("form")!.requestSubmit();
    expect(sent).not.toHaveBeenCalled();
    await answers();
    expect(field().value).toBe("byron@example.test");
    expect(sent).toHaveBeenCalledTimes(1);
    expect(sent).toHaveBeenCalledWith("byron@example.test");
  });

  it("leaves a page alone that nobody touched, and its forms answer at once", async () => {
    await answers();
    expect(field().value).toBe("");
    expect(box.querySelector("textarea")!.value).toBe("as it was");
    expect(sent).not.toHaveBeenCalled();
    act(() => box.querySelector("form")!.requestSubmit());
    expect(sent).toHaveBeenCalledTimes(1);
  });
});
