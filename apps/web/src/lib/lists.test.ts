import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ts from "typescript";

const root = join(__dirname, "..");
type Tag = ts.JsxOpeningElement | ts.JsxSelfClosingElement;

/** Lists people pick from. A Select or MultiSelect is searchable by default (app/providers.tsx). */
const LISTS = new Set(["Select", "MultiSelect", "NativeSelect"]);

/**
 * Words that name things that grow with use: providers, models, people, spaces, folders, lists…
 * A list built from one of them can get long, so it must stay searchable (AGENTS.md, "Lists").
 */
const GROWS =
  /\.data\b|provider|model|space|workspace|member|people|person|candidate|list|calendar|address|drive|voice|label|account|folder|file|topic|other|writable|managed|usable|catalog|backend|target|zone|user|server/i;

const attribute = (tag: Tag, name: string) =>
  tag.attributes.properties.find(
    (p): p is ts.JsxAttribute => ts.isJsxAttribute(p) && p.name.getText() === name,
  );

/** `searchable={false}`, or a NativeSelect, which cannot be searched at all. */
function notSearchable(tag: Tag): boolean {
  if (tag.tagName.getText() === "NativeSelect") return true;
  const a = attribute(tag, "searchable");
  const init = a?.initializer;
  return Boolean(init && ts.isJsxExpression(init) && init.expression?.kind === ts.SyntaxKind.FalseKeyword);
}

/** What a list's options are built from: `PROFILES` in `PROFILES.map(…)`, `drives` in `[…, ...drives.map(…)]`. */
function sources(node: ts.Expression): string[] {
  if (ts.isParenthesizedExpression(node) || ts.isAsExpression(node)) return sources(node.expression);
  if (ts.isStringLiteral(node) || ts.isNumericLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node))
    return [];
  if (ts.isArrayLiteralExpression(node)) {
    return node.elements.flatMap((e) => {
      if (ts.isSpreadElement(e)) return sources(e.expression);
      if (ts.isObjectLiteralExpression(e)) {
        const value = e.properties.find(
          (p): p is ts.PropertyAssignment => ts.isPropertyAssignment(p) && p.name.getText() === "value",
        );
        return value ? sources(value.initializer) : [];
      }
      return sources(e);
    });
  }
  if (ts.isCallExpression(node)) {
    const callee = node.expression;
    if (ts.isPropertyAccessExpression(callee)) {
      if (["map", "filter", "sort", "slice", "concat", "flatMap"].includes(callee.name.text)) {
        return sources(callee.expression);
      }
      if (callee.expression.getText() === "Object" && node.arguments[0]) return sources(node.arguments[0]);
    }
    return [callee.getText()];
  }
  return [node.getText()];
}

/** A constant (`PERIODS`) or a value written in the code: it does not grow. */
const FIXED = /^[A-Z][A-Z0-9_]*$|^String\(/;

/** The lists that cannot be searched although their options grow, as `file:line data`. */
function unsearchableGrowingLists(): string[] {
  const found: string[] = [];
  const walkDir = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walkDir(path);
      else if (entry.name.endsWith(".tsx")) check(path);
    }
  };
  const check = (path: string) => {
    const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true);
    const visit = (node: ts.Node) => {
      if (
        (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) &&
        LISTS.has(node.tagName.getText())
      ) {
        const data = attribute(node, "data")?.initializer;
        if (notSearchable(node) && data && ts.isJsxExpression(data) && data.expression) {
          const from = sources(data.expression).filter((x) => !FIXED.test(x));
          if (from.some((x) => GROWS.test(x))) {
            const line = source.getLineAndCharacterOfPosition(node.getStart()).line + 1;
            found.push(`${path.slice(root.length + 1)}:${line} ${data.expression.getText().slice(0, 80)}`);
          }
        }
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
  };
  walkDir(root);
  return found;
}

describe("lists", () => {
  it("can be searched wherever they can get long", () => {
    expect(unsearchableGrowingLists()).toEqual([]);
  });
});
