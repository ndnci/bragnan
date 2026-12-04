import { cookies, headers } from "next/headers";
import { getRequestConfig } from "next-intl/server";
import { isLocale, negotiateLocale, type Locale } from "@bragnan/i18n";

export const LOCALE_COOKIE = "bragnan_locale";

// No locale in URLs: the language is a per-user preference (cookie mirrors the server profile).
export default getRequestConfig(async () => {
  const cookieLocale = (await cookies()).get(LOCALE_COOKIE)?.value;
  const locale: Locale = isLocale(cookieLocale)
    ? cookieLocale
    : negotiateLocale((await headers()).get("accept-language"));
  const messages = (await import(`@bragnan/i18n/messages/${locale}.json`)).default;
  return { locale, messages };
});
