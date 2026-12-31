// Sample text in French, on purpose. cspell:ignore désactivé compte
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { createTranslator } from "next-intl";
import { describe, expect, it } from "vitest";
import { actionKey, actionLabel, detailLines, entryTitle, type AuditTranslate } from "./audit";

const dir = join(__dirname, "../../../../packages/i18n/messages");
const locales = readdirSync(dir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""));

function translator(locale: string): AuditTranslate {
  const messages: unknown = JSON.parse(readFileSync(join(dir, `${locale}.json`), "utf8"));
  const create = createTranslator as unknown as (o: {
    locale: string;
    messages: unknown;
    namespace: string;
  }) => AuditTranslate;
  return create({ locale, messages, namespace: "audit" });
}

/** Actions the server writes; each has its sentence in every language. */
const ACTIONS = [
  "admin.user.deactivated",
  "admin.user.reactivated",
  "auth.login",
  "auth.api_token.created",
  "knowledge.added",
  "knowledge.removed",
  "workspace.create",
  "workspace.member.role",
  "vault.reveal",
];

/**
 * Names of the same shape as an action, in files that give the action of an entry to a function of
 * their own: kinds of notifications, purposes of a secret, fields… A new name goes here only when it
 * is never written in the log.
 */
const NOT_ACTIONS = new Set([
  "a.currency",
  "accounts.google.com",
  "app.bragnan.check",
  "app.secret",
  "assistant.two_factor",
  "bank.key",
  "billing.country",
  "card_issuer.billing",
  "card_issuer.use",
  "chatgpt.tokens.use.direct",
  "check.js",
  "dropbox.com",
  "emails.value",
  "instance.feature_request",
  "instance.feature_settled",
  "instance.mail",
  "instance.option",
  "instance.setting_request",
  "instance.setting_settled",
  "instance.terminal",
  "mcp.token",
  "name.familyname",
  "name.formatted",
  "name.givenname",
  "part.sandbox",
  "part.voice",
  "platform.token",
  "provider.call",
  "provider.key",
  "registry.decision",
  "registry.submission",
  "secret.fields",
  "updates.check",
  "user.reveal",
  "user.totp",
  "vault_source.read",
  "webauthn.create",
  "webauthn.get",
  "www.dropbox.com",
]);

/** The actions named where an entry of the log is made, in the Rust code. */
function written(): string[] {
  const crates = join(__dirname, "../../../../crates");
  const found = new Set<string>();
  for (const crate of readdirSync(crates)) {
    const src = join(crates, crate, "src");
    if (!existsSync(src)) continue;
    for (const file of readdirSync(src, { recursive: true, encoding: "utf8" })) {
      if (!file.endsWith(".rs")) continue;
      const code = readFileSync(join(src, file), "utf8");
      for (const [, action] of code.matchAll(/AuditEntry::new\(\s*"([a-z_.]+)"/g)) found.add(action!);
      // An entry made by a function that is given its action: every name of the file is looked at.
      if (!/AuditEntry::new\(\s*[^"\s]/.test(code)) continue;
      for (const [, name] of code.split("#[cfg(test)]")[0]!.matchAll(/"([a-z_]+(?:\.[a-z_]+)+)"/g)) {
        if (!NOT_ACTIONS.has(name!)) found.add(name!);
      }
    }
  }
  return [...found].sort();
}

describe("audit log wording", () => {
  it("has a sentence for each action the server writes", () => {
    const t = translator("en");
    const actions = written();
    expect(actions.length).toBeGreaterThan(50);
    expect(actions.filter((a) => !t.has(`actions.${actionKey(a)}`))).toEqual([]);
    // It reads all the code of the server, which a busy disk gives slowly.
  }, 30_000);

  it("says each action in every language, never as its code", () => {
    for (const locale of locales) {
      const t = translator(locale);
      for (const action of ACTIONS) {
        const label = actionLabel(t, action);
        expect(label, `${locale} ${action}`).not.toMatch(/[._]|^actions/);
        expect(label.length).toBeGreaterThan(3);
      }
    }
  });

  it("names an unknown action by its area, or as another action", () => {
    const t = translator("en");
    expect(actionLabel(t, "vault.something_new")).toBe("Another action on the vault");
    expect(actionLabel(t, "zeppelin.launch")).toBe("Another action");
  });

  it("adds what the entry is about when the server named it", () => {
    const t = translator("en");
    expect(entryTitle(t, "knowledge.added", "handbook.docx")).toBe(
      "Added a document to a knowledge base: handbook.docx",
    );
    expect(entryTitle(t, "knowledge.added", null)).toBe("Added a document to a knowledge base");
    expect(entryTitle(translator("fr"), "admin.user.deactivated", "Bob")).toBe(
      "A désactivé un compte\u00a0: Bob",
    );
  });

  it("shows only the details that help, in words", () => {
    const t = translator("en");
    const role = (r: string) => ({ admin: "Admin" })[r] ?? r;
    expect(detailLines(t, { revoked: 3, kind: "web", app_id: "x" }, null, role)).toEqual([
      "3 sessions, tokens and links revoked",
    ]);
    expect(detailLines(t, { role: "admin" }, "Bob", role)).toEqual(["Person: Bob", "Role: Admin"]);
    expect(detailLines(t, { version: 1 }, null, role)).toEqual([]);
    expect(detailLines(t, { revoked: 0, via: "scim" }, null, role)).toEqual([
      "Through the company directory",
    ]);
    expect(detailLines(t, { via: "cli" }, null, role)).toEqual([]);
    expect(detailLines(t, { version: 2, count: 1 }, null, role)).toEqual(["1 item", "Version 2"]);
  });
});
