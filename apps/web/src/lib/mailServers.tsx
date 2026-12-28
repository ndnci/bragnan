"use client";

import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { fieldErrors } from "./errors";

export type MailSecurity = "tls" | "starttls" | "none";
type Server = [host: string, port: number, security: MailSecurity];

/** Well-known servers, to fill a form; every value stays editable. */
export const mailServers: Record<string, { label: string; imap?: Server; smtp: Server }> = {
  gmail: {
    label: "Gmail",
    imap: ["imap.gmail.com", 993, "tls"],
    smtp: ["smtp.gmail.com", 465, "tls"],
  },
  icloud: {
    label: "iCloud",
    imap: ["imap.mail.me.com", 993, "tls"],
    smtp: ["smtp.mail.me.com", 587, "starttls"],
  },
  fastmail: {
    label: "Fastmail",
    imap: ["imap.fastmail.com", 993, "tls"],
    smtp: ["smtp.fastmail.com", 465, "tls"],
  },
  // Only sends: for the server's outgoing email, not for a person's mailbox.
  brevo: { label: "Brevo", smtp: ["smtp-relay.brevo.com", 587, "starttls"] },
};

/** Connection failures the servers can report. */
const SERVER_ERRORS = new Set([
  "auth_failed",
  "unreachable",
  "way_out",
  "tls",
  "not_allowed",
  "tls_required",
  "protocol",
]);

export function useServerError() {
  const t = useTranslations("mail");
  return (code: string) => (SERVER_ERRORS.has(code) ? t(`errors.${code}`) : null);
}

/** Field errors, with server failures in the words of the mail screens. */
export function useMailErrors(err: unknown): Record<string, string> {
  const tc = useTranslations();
  const serverError = useServerError();
  if (!(err instanceof ApiError)) return {};
  const fields = err.fields.filter((f) => !serverError(f.code));
  const own = err.fields.flatMap((f) => {
    const said = serverError(f.code);
    return said ? [[f.field, said] as const] : [];
  });
  const rest = new ApiError(err.status, { code: err.code, fields });
  return { ...fieldErrors(rest, tc), ...Object.fromEntries(own) };
}
