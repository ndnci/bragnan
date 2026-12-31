import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ts from "typescript";

const root = join(__dirname, "..");

/** Every JSX tag of the app, with its file and line. */
function eachTag(visit: (tag: ts.JsxOpeningElement | ts.JsxSelfClosingElement, at: string) => void) {
  const walkDir = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walkDir(path);
      else if (entry.name.endsWith(".tsx")) {
        const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true);
        const walk = (node: ts.Node) => {
          if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
            const line = source.getLineAndCharacterOfPosition(node.getStart()).line + 1;
            visit(node, `${path.slice(root.length + 1)}:${line}`);
          }
          ts.forEachChild(node, walk);
        };
        walk(source);
      }
    }
  };
  walkDir(root);
}

const name = (tag: ts.JsxOpeningElement | ts.JsxSelfClosingElement) => tag.tagName.getText();
const element = (tag: ts.JsxOpeningElement | ts.JsxSelfClosingElement) =>
  ts.isJsxOpeningElement(tag) ? tag.parent : tag;

function attribute(tag: ts.JsxOpeningElement | ts.JsxSelfClosingElement, wanted: string) {
  const a = tag.attributes.properties.find(
    (p): p is ts.JsxAttribute => ts.isJsxAttribute(p) && p.name.getText() === wanted,
  );
  if (!a) return undefined;
  const init = a.initializer;
  return init && ts.isStringLiteral(init) ? init.text : (init?.getText() ?? "");
}

/** Says what it does on hover: a tooltip, or the reason why it is off (which carries its own words). */
const SAYS = new Set(["Tooltip", "Tooltip.Floating", "DisabledReason", "Explained"]);

/** A Button that holds an icon and no word. */
function iconOnly(tag: ts.JsxOpeningElement | ts.JsxSelfClosingElement): boolean {
  if (name(tag) !== "Button" || !ts.isJsxOpeningElement(tag)) return false;
  const inside = tag.parent.children.filter((c) => !ts.isJsxText(c) || c.text.trim() !== "");
  return (
    inside.length > 0 && inside.every((c) => ts.isJsxSelfClosingElement(c) && /^Icon[A-Z]/.test(name(c)))
  );
}

/** Fields a button can stand beside, on one line. */
const FIELDS = new Set([
  "TextInput",
  "PasswordInput",
  "NumberInput",
  "Select",
  "MultiSelect",
  "TagsInput",
  "Autocomplete",
  "FileInput",
]);
const BUTTONS = new Set(["Button", "SubmitButton"]);
/** Wrappers that hold one control: the button inside is the one on the line. */
const THROUGH = new Set(["DisabledReason", "Tooltip", "FileButton"]);

describe("controls", () => {
  it("say whether they are on in a menu: a plain item loses the role it is given, a MenuCheck has it", () => {
    const lost: string[] = [];
    eachTag((tag, at) => {
      if (name(tag) !== "Menu.Item") return;
      if (attribute(tag, "role") !== undefined || attribute(tag, "aria-checked") !== undefined) lost.push(at);
    });
    expect(lost).toEqual([]);
  });

  it("say what they do when they are only an icon", () => {
    const silent: string[] = [];
    eachTag((tag, at) => {
      if (name(tag) !== "ActionIcon" && !iconOnly(tag)) return;
      for (let up: ts.Node | undefined = element(tag).parent; up; up = up.parent) {
        if (ts.isJsxElement(up) && SAYS.has(name(up.openingElement))) return;
        // Another control or a list item: what is above speaks of something else.
        if (ts.isJsxElement(up) && !/\.|^Indicator$/.test(name(up.openingElement))) break;
      }
      silent.push(`${at} ${attribute(tag, "aria-label") ?? "no name"}`);
    });
    expect(silent.join("\n")).toBe("");
  });

  it("are as tall as the field beside them", () => {
    const uneven: string[] = [];
    eachTag((tag, at) => {
      if (!ts.isJsxOpeningElement(tag)) return;
      const classes = attribute(tag, "className") ?? "";
      if (!/\bflex\b/.test(classes) || /\bflex-col\b/.test(classes)) return;
      const fields: string[] = [];
      const buttons: string[] = [];
      const look = (node: ts.Node) => {
        if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) {
          const child = ts.isJsxElement(node) ? node.openingElement : node;
          if (FIELDS.has(name(child))) fields.push(attribute(child, "size") ?? "sm");
          else if (BUTTONS.has(name(child))) buttons.push(attribute(child, "size") ?? "sm");
          else if (THROUGH.has(name(child))) ts.forEachChild(node, look);
          return;
        }
        ts.forEachChild(node, look);
      };
      tag.parent.children.forEach(look);
      if (fields.length > 0 && buttons.some((b) => !fields.includes(b))) {
        uneven.push(`${at} fields ${fields.join(",")} buttons ${buttons.join(",")}`);
      }
    });
    expect(uneven.join("\n")).toBe("");
  });
});
