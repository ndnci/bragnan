// Accents in a search are ignored on purpose. cspell:ignore Libéro
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { OTHER, findProvider, mailProviders, matchesProvider, providerOfAccount } from "./mailProviders";

type Tree = { [k: string]: string | Tree };
const messages = join(__dirname, "../../../../packages/i18n/messages");
const english = JSON.parse(readFileSync(join(messages, "en.json"), "utf8")) as Tree;
const message = (key: string) =>
  key
    .split(".")
    .reduce<string | Tree | undefined>((n, k) => (typeof n === "object" ? n[k] : undefined), english);

describe("mail providers", () => {
  it("have unique ids, none of them the one for another server", () => {
    const ids = mailProviders.map((p) => p.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids).not.toContain(OTHER);
  });

  it("each say where their values come from, on the provider's own site over HTTPS", () => {
    for (const p of mailProviders) {
      expect(p.docs, p.id).toMatch(/^https:\/\/[a-z0-9.-]+\.[a-z]{2,}\//);
      if (p.kind === "password" && p.help) expect(p.help, p.id).toMatch(/^https:\/\//);
      if (p.kind === "bridge") expect(p.portsDocs, p.id).toMatch(/^https:\/\//);
    }
  });

  it("give a host, a port and a security mode for both servers when they take a password", () => {
    for (const p of mailProviders) {
      if (p.kind !== "password") continue;
      for (const s of [p.imap, p.smtp]) {
        expect(s.host, p.id).toMatch(/^[a-z0-9-]+(\.[a-z0-9-]+)+$/);
        expect(Number.isInteger(s.port) && s.port > 0 && s.port < 65536, p.id).toBe(true);
        expect(["tls", "starttls"], p.id).toContain(s.security);
      }
      // TLS from the first byte on the implicit ports, STARTTLS on the submission port.
      expect(p.imap.port === 993 ? p.imap.security : "tls", p.id).toBe("tls");
      if (p.smtp.port === 465) expect(p.smtp.security, p.id).toBe("tls");
      if (p.smtp.port === 587) expect(p.smtp.security, p.id).toBe("starttls");
    }
  });

  it("have their logo in the public files, or none for a letter badge", () => {
    for (const p of mailProviders) {
      if (!p.logo) continue;
      const file = join(__dirname, "../../public/mail-providers", `${p.logo}.svg`);
      expect(existsSync(file), p.id).toBe(true);
      expect(readFileSync(file, "utf8"), p.id).toMatch(/^<svg [^>]*viewBox="0 0 24 24"/);
    }
  });

  it("have the words the form shows for them", () => {
    for (const p of mailProviders) {
      if (p.kind === "password" && p.note)
        expect(message(`mail.providerNotes.${p.id}`), p.id).toBeTypeOf("string");
      if (p.kind === "unsupported") expect(message(`mail.unsupported.${p.id}`), p.id).toBeTypeOf("string");
      if (p.kind === "password")
        for (const n of p.needs) expect(message(`mail.needs.${n}`)).toBeTypeOf("string");
      const oauth = p.kind === "oauth" || p.kind === "password" ? p.oauth : undefined;
      if (oauth)
        for (const k of ["with", "notConfigured", "adminHint"])
          expect(message(`mail.oauth.${k}.${oauth}`), `${p.id} ${k}`).toBeTypeOf("string");
    }
  });

  it("are found by name, by another name or by an address, whatever the case and accents", () => {
    const found = (q: string) => mailProviders.filter((p) => matchesProvider(p, q)).map((p) => p.id);
    expect(found("hotmail")).toEqual(["outlook"]);
    expect(found("ada@GMX.de")).toEqual(["gmx-net"]);
    expect(found("Tutanota")).toEqual(["tuta"]);
    expect(found("  ")).toHaveLength(mailProviders.length);
    expect(found("Libéro")).toEqual(["libero"]);
  });

  it("recognise the provider of an account from its server or its sign-in", () => {
    expect(providerOfAccount({ imap_host: "IMAP.fastmail.com" })?.id).toBe("fastmail");
    expect(providerOfAccount({ imap_host: "imap.gmail.com", oauth_provider: "google" })?.id).toBe("gmail");
    expect(providerOfAccount({ imap_host: "outlook.office365.com", oauth_provider: null })?.id).toBe(
      "outlook",
    );
    expect(providerOfAccount({ imap_host: "mail.example.org" })).toBeUndefined();
    expect(findProvider("gmail")?.kind).toBe("password");
  });
});
