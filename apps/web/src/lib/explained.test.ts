import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ts from "typescript";
import en from "@bragnan/i18n/messages/en.json";
import { PLAIN_BUTTONS } from "./plainButtons";

const root = join(__dirname, "..");
type Tag = ts.JsxOpeningElement | ts.JsxSelfClosingElement;

/** `disabled` of these is not a control that is off: the tooltip, the card or the dot simply does not show. */
const NOT_CONTROLS = new Set(["Tooltip", "HoverCard", "Indicator"]);
/** They say why themselves. */
const EXPLAINED = new Set(["SubmitButton"]);

const attribute = (tag: Tag, name: string) =>
  tag.attributes.properties.find(
    (p): p is ts.JsxAttribute => ts.isJsxAttribute(p) && p.name.getText() === name,
  );

/** `a.isPending || b.isLoading`: off for the time of a request, which the screen shows by itself. */
function onlyWaits(node: ts.Expression): boolean {
  if (ts.isParenthesizedExpression(node)) return onlyWaits(node.expression);
  if (ts.isBinaryExpression(node)) return onlyWaits(node.left) && onlyWaits(node.right);
  return /(^|\.)(isPending|isLoading|isFetching|busy)$/.test(node.getText());
}

/** `3`, `{count}` or `{list.length}`. */
function isCount(children: readonly ts.JsxChild[]): boolean {
  const said = children.filter((c) => !ts.isJsxText(c) || c.text.trim() !== "");
  const [only] = said;
  if (said.length !== 1 || !only) return false;
  if (ts.isJsxText(only)) return /^\d+$/.test(only.text.trim());
  if (!ts.isJsxExpression(only) || !only.expression) return false;
  return (
    ts.isNumericLiteral(only.expression) ||
    /(^|\.)(n|count|total|length|size)$/.test(only.expression.getText())
  );
}

/**
 * The controls that are off without a word, and the badges whose word nobody explains. A control is
 * fine inside `DisabledReason`, as a `SubmitButton`, or with `data-reason-shown`: the reason is then
 * written next to it. A word a person chose (a tag) goes in a `WordBadge`.
 */
function unexplained(file: string, text: string): string[] {
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const found: string[] = [];
  const at = (node: ts.Node) => `${file}:${source.getLineAndCharacterOfPosition(node.getStart()).line + 1}`;
  const look = (tag: Tag, children: readonly ts.JsxChild[], parents: string[]) => {
    const name = tag.tagName.getText();
    const disabled = attribute(tag, "disabled");
    if (disabled && !NOT_CONTROLS.has(name) && !EXPLAINED.has(name)) {
      const value = disabled.initializer;
      const waits = value && ts.isJsxExpression(value) && value.expression && onlyWaits(value.expression);
      if (!waits && !parents.includes("DisabledReason") && !attribute(tag, "data-reason-shown"))
        found.push(`${at(tag)} <${name}> is off without a reason`);
    }
    if (name === "Badge" && !isCount(children)) found.push(`${at(tag)} <Badge> without an explanation`);
  };
  const visit = (node: ts.Node, parents: string[]) => {
    if (ts.isJsxSelfClosingElement(node)) look(node, [], parents);
    if (ts.isJsxElement(node)) {
      look(node.openingElement, node.children, parents);
      parents = [...parents, node.openingElement.tagName.getText()];
    }
    ts.forEachChild(node, (c) => visit(c, parents));
  };
  visit(source, []);
  return found;
}

/** The words of a text of the catalog, or null. */
function said(key: string): string | null {
  let at: unknown = en;
  for (const part of key.split(".")) at = (at as Record<string, unknown> | undefined)?.[part];
  return typeof at === "string" ? at : null;
}

/** The English words of the buttons that nothing explains: no tooltip, nor `info` on what says why it is off. */
function bareButtons(file: string, text: string): string[] {
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const found: string[] = [];
  const words = (button: ts.JsxElement): string => {
    let home: ts.Node = button;
    while (home.parent && !ts.isSourceFile(home.parent)) home = home.parent;
    const catalogs = new Map(
      [...home.getText().matchAll(/const (\w+) = useTranslations\((?:"([^"]*)")?\)/g)].map((m) => [
        m[1],
        m[2],
      ]),
    );
    const written = button.children.map((c) => c.getText()).join(" ");
    const known = [...written.matchAll(/\b(\w+)\(([^)]*)/g)]
      .filter(([, name]) => catalogs.has(name))
      .flatMap(([, name, args]) =>
        [...(args ?? "").matchAll(/"([\w.]+)"/g)].map(([, key]) => {
          const at = catalogs.get(name);
          return said(at ? `${at}.${key}` : key!);
        }),
      )
      .filter((x) => x !== null);
    return known.join(" / ");
  };
  const visit = (node: ts.Node, told: boolean) => {
    if (ts.isJsxElement(node)) {
      const tag = node.openingElement;
      const name = tag.tagName.getText();
      if (name === "Button" && !told) {
        const label = words(node);
        // What is not in the catalog is a person's own word, or is chosen elsewhere.
        if (label) found.push(label);
      }
      told ||=
        name === "Tooltip" || name === "Explained" || (name === "DisabledReason" && !!attribute(tag, "info"));
    }
    ts.forEachChild(node, (c) => visit(c, told));
  };
  visit(source, false);
  return found;
}

describe("what the interface explains", () => {
  const check = (jsx: string) =>
    unexplained("a.tsx", `const a = ${jsx};`).map((p) => p.replace("a.tsx:1 ", ""));

  it("wants a reason for a control that is off", () => {
    const off = ["<Button> is off without a reason"];
    expect(check("<Button disabled={!name}>Save</Button>")).toEqual(off);
    expect(check("<Button disabled>Save</Button>")).toEqual(off);
    expect(check("<Button disabled={save.isPending || !name}>Save</Button>")).toEqual(off);
    expect(check("<Button disabled={save.isPending}>Save</Button>")).toEqual([]);
    expect(check("<SubmitButton disabled={!name}>Save</SubmitButton>")).toEqual([]);
    expect(check("<Switch disabled={!name} data-reason-shown />")).toEqual([]);
    expect(
      check("<DisabledReason reason={why}><Button disabled={!name}>Save</Button></DisabledReason>"),
    ).toEqual([]);
  });

  it("wants an explanation for a badge that holds a word", () => {
    const word = ["<Badge> without an explanation"];
    expect(check('<Badge>{t("default")}</Badge>')).toEqual(word);
    expect(check("<Badge>Default</Badge>")).toEqual(word);
    expect(check("<Badge>{list.length} shared</Badge>")).toEqual(word);
    expect(check("<Badge>{list.length}</Badge>")).toEqual([]);
    expect(check("<InfoBadge info={why}>Default</InfoBadge>")).toEqual([]);
  });

  it("is explained everywhere", () => {
    const files = readdirSync(root, { recursive: true, encoding: "utf8" }).filter(
      (f) => f.endsWith(".tsx") && !f.endsWith("Explain.tsx"),
    );
    expect(files.length).toBeGreaterThan(50);
    expect(files.flatMap((f) => unexplained(f, readFileSync(join(root, f), "utf8")))).toEqual([]);
  });

  it("wants an explanation for a button whose name is not enough", () => {
    const bare = (jsx: string) =>
      bareButtons("a.tsx", `function A() { const t = useTranslations("common"); return ${jsx}; }`);
    expect(bare('<Button>{t("cancel")}</Button>')).toEqual(["Cancel"]);
    expect(bare('<Explained info={why}><Button>{t("cancel")}</Button></Explained>')).toEqual([]);
    expect(
      bare('<DisabledReason info={why} reason={off}><Button>{t("cancel")}</Button></DisabledReason>'),
    ).toEqual([]);
    expect(bare('<DisabledReason reason={off}><Button>{t("cancel")}</Button></DisabledReason>')).toEqual([
      "Cancel",
    ]);
  });

  // A new button is here for the first time: what does somebody who sees it wonder? Its answer goes in `Explained`,
  // from `tips` in the catalogs. Only words that leave no question are added to the list of plainButtons.ts.
  it("explains every button, but those whose words are enough", () => {
    const files = readdirSync(root, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".tsx"));
    const bare = files.flatMap((f) =>
      bareButtons(f, readFileSync(join(root, f), "utf8"))
        .filter((label) => !PLAIN_BUTTONS.has(label))
        .map((label) => `${f}: ${label}`),
    );
    expect(bare).toEqual([]);
  });
});
