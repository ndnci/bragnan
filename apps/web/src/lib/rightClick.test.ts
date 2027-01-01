// @vitest-environment jsdom
// Sample text in another language, on purpose. cspell:ignore Marquer Passeport terminée
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { browsersOwn, inGroups, moreActs, placeAt, thingAt } from "./rightClick";

const says = { open: "Open", close: "Close" };
const at = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const labels = (selector: string) => thingAt(at(selector), says)?.acts.map((a) => a.label);

beforeEach(() => {
  document.body.innerHTML = "";
});

describe("the menu of a right-click", () => {
  it("offers what the buttons of a row do, under their short names", () => {
    document.body.innerHTML = `<ul><li id="row">
      <button class="words text-start"><span class="truncate">budget.pdf</span><span id="size">2 MB</span></button>
      <button aria-label="Rename budget.pdf" data-does="Rename"><svg id="pen"></svg></button>
      <button aria-label="Delete budget.pdf" data-does="Delete" style="--ai-color: var(--mantine-color-red-6)"></button>
    </li></ul>`;
    const pressed = vi.fn();
    at("[data-does=Rename]").addEventListener("click", pressed);
    const thing = thingAt(at("#size"), says)!;
    expect(thing.name).toBe("budget.pdf");
    expect(thing.acts.map((a) => a.label)).toEqual(["Open", "Rename", "Delete"]);
    expect(thing.acts[1]!.icon?.id).toBe("pen");
    thing.acts[1]!.run!();
    expect(pressed).toHaveBeenCalledOnce();
    expect(inGroups(thing.acts, ["Open"]).map((g) => g.map((a) => a.label))).toEqual([
      ["Open"],
      ["Rename"],
      ["Delete"],
    ]);
  });

  it("keeps the spaces that hold a sign to its word", () => {
    document.body.innerHTML = `<ul><li id="row" data-thing="x"><button>Marquer «\u00a0Passeport\u00a0»
      comme terminée</button></li></ul>`;
    expect(labels("#row")).toEqual(["Marquer «\u00a0Passeport\u00a0» comme terminée"]);
  });

  it("says why something is off, and leaves out what waits for the server", () => {
    document.body.innerHTML = `<ul><li id="row">
      <span data-disabled-reason="Only its owner can."><button disabled>Share</button></span>
      <button disabled>Save</button><button data-loading="true">Send</button>
    </li></ul>`;
    const acts = thingAt(at("#row"), says)!.acts;
    expect(acts.map((a) => [a.label, a.off])).toEqual([["Share", "Only its owner can."]]);
  });

  it("shows whether a switch is on", () => {
    document.body.innerHTML = `<ul><li id="row"><label for="s">Active</label><input id="s" type="checkbox" role="switch" checked>
      <button aria-pressed="false" aria-label="Favorite"></button></li></ul>`;
    expect(thingAt(at("#row"), says)!.acts.map((a) => [a.label, a.on])).toEqual([
      ["Active", true],
      ["Favorite", false],
    ]);
  });

  it("is that of the nearest thing with something to do, never of a thing inside it", () => {
    document.body.innerHTML = `<ul><li id="outer"><button>Archive</button>
      <ul><li id="inner"><button>Remove</button></li><li id="empty">Nothing here</li></ul></li></ul>`;
    expect(labels("#inner")).toEqual(["Remove"]);
    expect(labels("#empty")).toEqual(["Archive"]);
    expect(labels("#outer")).toEqual(["Archive"]);
  });

  it("is that of an answer over a list written in it, not of its lines", () => {
    document.body.innerHTML = `<section data-thing="Answer"><button>Copy</button>
      <div class="markdown"><ul><li id="line">One <a href="/tasks">task</a></li></ul></div></section>`;
    expect(thingAt(at("#line"), says)).toMatchObject({ name: "Answer", acts: [{ label: "Copy" }] });
  });

  it("leaves out the choices of a form, a list or tabs", () => {
    document.body.innerHTML = `<ul><li id="row"><form><button>Save</button></form>
      <div role="radiogroup"><button>Day</button></div><button aria-haspopup="listbox">Euro</button><button>Delete</button></li></ul>`;
    expect(labels("#row")).toEqual(["Delete"]);
  });

  it("adds what is only on the screen of the thing", () => {
    document.body.innerHTML = `<ul><li id="row"><button class="text-start">Call the bank</button></li></ul>`;
    moreActs.set(at("#row"), () => [{ id: "copy", label: "Duplicate", run: vi.fn() }]);
    expect(labels("#row")).toEqual(["Open", "Duplicate"]);
  });

  it("offers on an empty place what the card there, or its screen, has at its top", () => {
    document.body.innerHTML = `<div role="dialog"><div data-place-acts="screen"><button>New task</button></div>
      <section><div><h3>Files</h3><div data-place-acts><button>New folder</button></div></div><p id="in">Empty</p></section>
      <p id="out">Empty</p></div>`;
    expect(placeAt(at("#in"), says)).toMatchObject({ name: "Files", acts: [{ label: "New folder" }] });
    expect(placeAt(at("#out"), says)?.acts.map((a) => a.label)).toEqual(["New task"]);
    expect(placeAt(document.body, says)).toBeNull();
  });

  it("offers what the page does between its widgets, under the name of the page", () => {
    document.body.innerHTML = `<main><div data-place="My day"><div><div data-place-acts="screen"><button>Add a widget</button></div></div>
      <section id="widget" data-thing="Clock"><div><h2>Clock</h2></div><p id="time">10:00</p></section>
      <p id="between">Nothing here</p></div></main>`;
    // The name of the first widget is not the name of the page.
    expect(placeAt(at("#between"), says)).toMatchObject({
      name: "My day",
      acts: [{ label: "Add a widget" }],
    });
    // A widget with nothing to do leaves the place to its page.
    expect(thingAt(at("#time"), says)).toBeNull();
    expect(placeAt(at("#time"), says)?.name).toBe("My day");
    moreActs.set(at("#widget"), () => [{ id: "edit", label: "Change this widget", run: vi.fn() }]);
    expect(thingAt(at("#time"), says)).toMatchObject({
      name: "Clock",
      acts: [{ label: "Change this widget" }],
    });
  });

  it("offers what a card has at its top before what the screen has, from a card inside it too", () => {
    document.body.innerHTML = `<main><div data-place-acts="screen"><button>New page</button></div>
      <section><div><h3>Files</h3><div data-place-acts><button>New folder</button></div></div>
        <section><p id="in">Empty</p></section></section></main>`;
    expect(placeAt(at("#in"), says)).toMatchObject({ name: "Files", acts: [{ label: "New folder" }] });
  });

  it("leaves out what is set aside for now", () => {
    document.body.innerHTML = `<section id="widget" data-thing="Timer"><div><button>Change</button></div>
      <div inert><button>Start</button></div></section>`;
    expect(labels("#widget")).toEqual(["Change"]);
  });

  it("leaves the menu of the browser where it is the useful one", () => {
    document.body.innerHTML = `<textarea id="writing"></textarea><input id="tick" type="checkbox">
      <a id="there" href="https://example.com/">There</a><a id="here" href="/tasks">Here</a><p id="text">Some words</p>`;
    const own = (id: string) => browsersOwn(at(`#${id}`));
    expect(["writing", "tick", "there", "here", "text"].map(own)).toEqual([true, false, true, false, false]);
    window.getSelection()!.selectAllChildren(at("#text"));
    expect(own("text")).toBe(true);
    expect(own("here")).toBe(false);
  });
});

/** Their name is needed whole, or they are not in a row. */
const WHOLE = [
  "components/Header.tsx",
  "components/run/RunSteps.tsx",
  // "Copy" twice in one item would not say which field.
  "components/panels/vault/ItemDetail.tsx",
];

describe("the short names of buttons", () => {
  it("are there for the menu when the name says the thing again", () => {
    const root = join(__dirname, "..");
    const missing: string[] = [];
    for (const file of readdirSync(root, { recursive: true, encoding: "utf8" })) {
      if (!file.endsWith(".tsx") || WHOLE.includes(file)) continue;
      const source = ts.createSourceFile(
        file,
        readFileSync(join(root, file), "utf8"),
        ts.ScriptTarget.Latest,
        true,
        ts.ScriptKind.TSX,
      );
      const visit = (node: ts.Node, tip: string | null) => {
        if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) {
          const tag = ts.isJsxElement(node) ? node.openingElement : node;
          const said = (name: string) => {
            const found = tag.attributes.properties.find(
              (p): p is ts.JsxAttribute => ts.isJsxAttribute(p) && p.name.getText() === name,
            )?.initializer;
            return found && ts.isJsxExpression(found) ? (found.expression?.getText() ?? null) : null;
          };
          const name = tag.tagName.getText();
          if (name === "Tooltip") tip = said("label");
          // The words written on a `Button` are its short name already.
          else if (/ActionIcon|UnstyledButton|button/.test(name)) {
            const whole = said("aria-label");
            // `t("rename")` on the tooltip, `t("renameNamed", { name })` for who only hears it.
            if (tip && /^\w+\(/.test(tip) && whole && /[{$]/.test(whole) && whole !== tip)
              if (!said("data-does") && !said("data-info"))
                missing.push(
                  `${file}:${source.getLineAndCharacterOfPosition(tag.getStart()).line + 1} ${whole}`,
                );
            tip = null;
          }
        }
        ts.forEachChild(node, (c) => visit(c, tip));
      };
      visit(source, null);
    }
    expect(missing).toEqual([]);
  });
});
