/** Interface language: the person's choice on the instance, otherwise the browser's. */
import type { ReactNode } from "react";
import { browser } from "wxt/browser";
import { IntlProvider } from "use-intl";
import { defaultLocale, direction, isLocale, localeOf, type Locale } from "@bragnan/i18n";
import ar from "@bragnan/i18n/messages/extension/ar.json";
import az from "@bragnan/i18n/messages/extension/az.json";
import da from "@bragnan/i18n/messages/extension/da.json";
import de from "@bragnan/i18n/messages/extension/de.json";
import en from "@bragnan/i18n/messages/extension/en.json";
import es from "@bragnan/i18n/messages/extension/es.json";
import fi from "@bragnan/i18n/messages/extension/fi.json";
import fr from "@bragnan/i18n/messages/extension/fr.json";
import hi from "@bragnan/i18n/messages/extension/hi.json";
import hy from "@bragnan/i18n/messages/extension/hy.json";
import it from "@bragnan/i18n/messages/extension/it.json";
import ja from "@bragnan/i18n/messages/extension/ja.json";
import ka from "@bragnan/i18n/messages/extension/ka.json";
import ko from "@bragnan/i18n/messages/extension/ko.json";
import nb from "@bragnan/i18n/messages/extension/nb.json";
import nl from "@bragnan/i18n/messages/extension/nl.json";
import pt from "@bragnan/i18n/messages/extension/pt.json";
import ru from "@bragnan/i18n/messages/extension/ru.json";
import sv from "@bragnan/i18n/messages/extension/sv.json";
import tr from "@bragnan/i18n/messages/extension/tr.json";
import uk from "@bragnan/i18n/messages/extension/uk.json";
import zh from "@bragnan/i18n/messages/extension/zh.json";

const catalogs: Record<Locale, typeof en> = {
  en,
  fr,
  es,
  it,
  de,
  nl,
  pt,
  sv,
  da,
  nb,
  fi,
  zh,
  ja,
  ko,
  ar,
  hi,
  az,
  hy,
  ka,
  tr,
  ru,
  uk,
};

function browserLocale(): Locale {
  return localeOf(browser.i18n.getUILanguage()) ?? defaultLocale;
}

export function I18n({ locale, children }: { locale?: string | null; children: ReactNode }) {
  const chosen: Locale = isLocale(locale) ? locale : browserLocale();
  document.documentElement.lang = chosen;
  document.documentElement.dir = direction(chosen);
  return (
    <IntlProvider
      locale={chosen}
      messages={catalogs[chosen]}
      timeZone={Intl.DateTimeFormat().resolvedOptions().timeZone}
      onError={() => undefined}
    >
      {children}
    </IntlProvider>
  );
}
