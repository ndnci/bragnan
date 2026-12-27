import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ts from "typescript";

type Tree = { [k: string]: string | Tree };
const root = join(__dirname, "..");
const catalog = JSON.parse(
  readFileSync(join(root, "../../../packages/i18n/messages/en.json"), "utf8"),
) as Tree;

function message(key: string): string | undefined {
  let node: string | Tree | undefined = catalog;
  for (const part of key.split(".")) node = typeof node === "object" ? node[part] : undefined;
  return typeof node === "string" ? node : undefined;
}

/** Variables and tags a message needs, leaving out the text quoted for ICU ('{date}') and the words of `=0 {Add}`. */
function needs(text: string) {
  const plain = text.replace(/'[{<][^']*'/g, "");
  return {
    vars: [...plain.matchAll(/(?<!=\d+ )\{(\w+)\s*[,}]/g)].map((m) => m[1]!),
    tags: [...plain.matchAll(/<(\w+)>/g)].map((m) => m[1]!),
  };
}

/** The literal keys an argument can take: "a", or both sides of `x ? "a" : "b"`. */
function literals(node: ts.Expression | undefined): string[] {
  if (!node) return [];
  if (ts.isStringLiteralLike(node)) return [node.text];
  if (ts.isParenthesizedExpression(node)) return literals(node.expression);
  if (ts.isConditionalExpression(node)) return [...literals(node.whenTrue), ...literals(node.whenFalse)];
  return [];
}

/** Every problem of the `t("…")` calls of one file whose key and namespace are written out. */
function problems(file: string): string[] {
  const source = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);
  const found: string[] = [];
  const visit = (node: ts.Node, scope: Map<string, string | null>) => {
    if (ts.isFunctionLike(node) || ts.isBlock(node)) scope = new Map(scope);
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      const init = node.initializer;
      if (ts.isCallExpression(init) && init.expression.getText() === "useTranslations") {
        const ns = init.arguments[0];
        scope.set(node.name.text, !ns ? "" : ts.isStringLiteralLike(ns) ? `${ns.text}.` : null);
      }
    }
    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      const isRich = ts.isPropertyAccessExpression(callee) && callee.name.text === "rich";
      const fn = isRich ? callee.expression : callee;
      const ns = ts.isIdentifier(fn) ? scope.get(fn.text) : undefined;
      if (ns != null) {
        const args = node.arguments[1];
        const given = new Set<string>();
        let open = Boolean(args && !ts.isObjectLiteralExpression(args));
        if (args && ts.isObjectLiteralExpression(args))
          for (const p of args.properties) {
            if (ts.isSpreadAssignment(p)) open = open || p.expression.getText() !== "rich";
            else if (p.name) given.add(p.name.getText());
          }
        for (const key of literals(node.arguments[0])) {
          const at = `${file.slice(root.length + 1)}:${source.getLineAndCharacterOfPosition(node.getStart()).line + 1} ${ns}${key}`;
          const text = message(ns + key);
          if (text === undefined) {
            found.push(`${at}: no such message`);
            continue;
          }
          const { vars, tags } = needs(text);
          if (tags.length && !isRich) found.push(`${at}: has tags, use t.rich`);
          if (!open) for (const v of vars) if (!given.has(v)) found.push(`${at}: {${v}} is not given`);
        }
      }
    }
    ts.forEachChild(node, (c) => visit(c, scope));
  };
  visit(source, new Map());
  return found;
}

describe("messages used by the interface", () => {
  it("exist and get every value they need", () => {
    const files = readdirSync(root, { recursive: true, encoding: "utf8" })
      .filter((f) => f.endsWith(".tsx"))
      .map((f) => join(root, f));
    expect(files.length).toBeGreaterThan(50);
    expect(files.flatMap(problems)).toEqual([]);
  });
});
