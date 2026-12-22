import { cookies, headers } from "next/headers";
import { getRequestConfig } from "next-intl/server";
import { isLocale, negotiateLocale, type Locale } from "@bragnan/i18n";
import { withLimits } from "@bragnan/i18n/limits";

export const LOCALE_COOKIE = "bragnan_locale";

// No locale in URLs: the language is a per-user preference (cookie mirrors the server profile).
export default getRequestConfig(async () => {
  // The static demo (ADR-0047) is rendered once, in English; the browser switches it (DemoIntl).
  if (process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1") {
    return {
      locale: "en",
      messages: withLimits((await import("@bragnan/i18n/messages/en.json")).default, "en"),
    };
  }
  const cookieLocale = (await cookies()).get(LOCALE_COOKIE)?.value;
  const locale: Locale = isLocale(cookieLocale)
    ? cookieLocale
    : negotiateLocale((await headers()).get("accept-language"));
  const messages = (await import(`@bragnan/i18n/messages/${locale}.json`)).default;
  return { locale, messages: withLimits(messages, locale) };
});
