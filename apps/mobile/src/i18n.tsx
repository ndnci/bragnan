/** Interface language: the person's choice on the instance, otherwise this phone's language. */
import { useEffect, type ReactNode } from "react";
import { I18nManager } from "react-native";
import { getLocales } from "expo-localization";
import { IntlProvider } from "use-intl";
import { defaultLocale, direction, isLocale, localeOf, type Locale } from "@bragnan/i18n";
import ar from "@bragnan/i18n/messages/mobile/ar.json";
import az from "@bragnan/i18n/messages/mobile/az.json";
import da from "@bragnan/i18n/messages/mobile/da.json";
import de from "@bragnan/i18n/messages/mobile/de.json";
import en from "@bragnan/i18n/messages/mobile/en.json";
import es from "@bragnan/i18n/messages/mobile/es.json";
import fi from "@bragnan/i18n/messages/mobile/fi.json";
import fr from "@bragnan/i18n/messages/mobile/fr.json";
import hi from "@bragnan/i18n/messages/mobile/hi.json";
import hy from "@bragnan/i18n/messages/mobile/hy.json";
import it from "@bragnan/i18n/messages/mobile/it.json";
import ja from "@bragnan/i18n/messages/mobile/ja.json";
import ka from "@bragnan/i18n/messages/mobile/ka.json";
import ko from "@bragnan/i18n/messages/mobile/ko.json";
import nb from "@bragnan/i18n/messages/mobile/nb.json";
import nl from "@bragnan/i18n/messages/mobile/nl.json";
import pt from "@bragnan/i18n/messages/mobile/pt.json";
import ru from "@bragnan/i18n/messages/mobile/ru.json";
import sv from "@bragnan/i18n/messages/mobile/sv.json";
import tr from "@bragnan/i18n/messages/mobile/tr.json";
import uk from "@bragnan/i18n/messages/mobile/uk.json";
import shared from "@bragnan/i18n/messages/shared/mobile.json";
import zh from "@bragnan/i18n/messages/mobile/zh.json";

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

export function deviceLocale(): Locale {
  for (const l of getLocales()) {
    const locale = localeOf(l.languageCode);
    if (locale) return locale;
  }
  return defaultLocale;
}

export function I18n({ locale, children }: { locale?: string | null; children: ReactNode }) {
  const chosen: Locale = isLocale(locale) ? locale : deviceLocale();
  // The phone lays its screens out once, as the app starts: a change of side shows the next time.
  useEffect(() => {
    const rtl = direction(chosen) === "rtl";
    if (I18nManager.isRTL === rtl) return;
    I18nManager.allowRTL(rtl);
    I18nManager.forceRTL(rtl);
  }, [chosen]);
  return (
    <IntlProvider
      locale={chosen}
      messages={{ ...catalogs[chosen], shared: shared[chosen] }}
      timeZone={Intl.DateTimeFormat().resolvedOptions().timeZone}
      onError={(e) => {
        // A text that cannot be written shows its key: said while developing, never to people.
        if (__DEV__) console.error(e);
      }}
    >
      {children}
    </IntlProvider>
  );
}
