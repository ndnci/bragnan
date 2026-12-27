import { useFormatter, useTranslations } from "next-intl";
import { ApiError } from "@bragnan/sdk";
import type { BankAccount } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";

/** An account by its name and the end of its number. */
export function accountName(a: Pick<BankAccount, "name" | "ending" | "bank">): string {
  return [a.bank, a.ending ? `${a.name} …${a.ending}` : a.name].filter(Boolean).join(" · ");
}

/** Why a bank could not be read, in words. */
export function useBankProblem() {
  const t = useTranslations("bank");
  return (code: string) => (t.has(`problems.${code}`) ? t(`problems.${code}`) : t("problems.other"));
}

/** Field errors of the forms of this screen, in its own words where it has some. */
export function useBankErrors(err: unknown) {
  const tc = useTranslations();
  const t = useTranslations("bank");
  const errs = fieldErrors(err, tc);
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      if (t.has(`problems.${f.code}`)) errs[f.field] = t(`problems.${f.code}`);
    }
  }
  return errs;
}

/** Amounts and days as the language of the person writes them. */
export function useMoney() {
  const format = useFormatter();
  return {
    money: (amount: string, currency: string) =>
      format.number(Number(amount), { style: "currency", currency }),
    /** Without a currency: a table does not say it. */
    amount: (amount: string) => format.number(Number(amount), { minimumFractionDigits: 2 }),
    day: (day: string) =>
      format.dateTime(new Date(`${day}T00:00:00Z`), { dateStyle: "medium", timeZone: "UTC" }),
  };
}
