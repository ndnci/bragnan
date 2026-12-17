import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ts from "typescript";

const root = join(__dirname, "..");
type Tag = ts.JsxOpeningElement | ts.JsxSelfClosingElement;

/** `disabled` of these is not a control that is off: the tooltip or the dot simply does not show. */
const NOT_CONTROLS = new Set(["Tooltip", "Indicator"]);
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
});
