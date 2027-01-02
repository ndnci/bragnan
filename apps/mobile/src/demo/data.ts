/** What the demo answers from (ADR-0129). It is large: only `openDemo` loads it, when somebody asks. */
import recording from "demo-recording";
import type { DemoTexts, Fiction, StartTexts } from "@bragnan/demo/engine";
import type { Locale } from "@bragnan/i18n";
import ar from "@bragnan/i18n/messages/demo/ar.json";
import az from "@bragnan/i18n/messages/demo/az.json";
import da from "@bragnan/i18n/messages/demo/da.json";
import de from "@bragnan/i18n/messages/demo/de.json";
import en from "@bragnan/i18n/messages/demo/en.json";
import es from "@bragnan/i18n/messages/demo/es.json";
import fi from "@bragnan/i18n/messages/demo/fi.json";
import fr from "@bragnan/i18n/messages/demo/fr.json";
import hi from "@bragnan/i18n/messages/demo/hi.json";
import hy from "@bragnan/i18n/messages/demo/hy.json";
import it from "@bragnan/i18n/messages/demo/it.json";
import ja from "@bragnan/i18n/messages/demo/ja.json";
import ka from "@bragnan/i18n/messages/demo/ka.json";
import ko from "@bragnan/i18n/messages/demo/ko.json";
import nb from "@bragnan/i18n/messages/demo/nb.json";
import nl from "@bragnan/i18n/messages/demo/nl.json";
import pt from "@bragnan/i18n/messages/demo/pt.json";
import ru from "@bragnan/i18n/messages/demo/ru.json";
import sv from "@bragnan/i18n/messages/demo/sv.json";
import tr from "@bragnan/i18n/messages/demo/tr.json";
import uk from "@bragnan/i18n/messages/demo/uk.json";
import zh from "@bragnan/i18n/messages/demo/zh.json";
import arStarts from "../../../../crates/pages/messages/ar.json";
import azStarts from "../../../../crates/pages/messages/az.json";
import daStarts from "../../../../crates/pages/messages/da.json";
import deStarts from "../../../../crates/pages/messages/de.json";
import enStarts from "../../../../crates/pages/messages/en.json";
import esStarts from "../../../../crates/pages/messages/es.json";
import fiStarts from "../../../../crates/pages/messages/fi.json";
import frStarts from "../../../../crates/pages/messages/fr.json";
import hiStarts from "../../../../crates/pages/messages/hi.json";
import hyStarts from "../../../../crates/pages/messages/hy.json";
import itStarts from "../../../../crates/pages/messages/it.json";
import jaStarts from "../../../../crates/pages/messages/ja.json";
import kaStarts from "../../../../crates/pages/messages/ka.json";
import koStarts from "../../../../crates/pages/messages/ko.json";
import nbStarts from "../../../../crates/pages/messages/nb.json";
import nlStarts from "../../../../crates/pages/messages/nl.json";
import ptStarts from "../../../../crates/pages/messages/pt.json";
import ruStarts from "../../../../crates/pages/messages/ru.json";
import svStarts from "../../../../crates/pages/messages/sv.json";
import trStarts from "../../../../crates/pages/messages/tr.json";
import ukStarts from "../../../../crates/pages/messages/uk.json";
import zhStarts from "../../../../crates/pages/messages/zh.json";
import words from "@bragnan/i18n/messages/shared/mobile-demo.json";
import contract from "@bragnan/sdk/openapi.json";

const fictions: Record<Locale, Fiction> = {
  ...{ ar, az, da, de, en, es, fi, fr, hi, hy, it },
  ...{ ja, ka, ko, nb, nl, pt, ru, sv, tr, uk, zh },
};

/** What the pages to begin with say: the server's own catalogs. */
const starts: Record<Locale, StartTexts> = {
  ar: arStarts,
  az: azStarts,
  da: daStarts,
  de: deStarts,
  en: enStarts,
  es: esStarts,
  fi: fiStarts,
  fr: frStarts,
  hi: hiStarts,
  hy: hyStarts,
  it: itStarts,
  ja: jaStarts,
  ka: kaStarts,
  ko: koStarts,
  nb: nbStarts,
  nl: nlStarts,
  pt: ptStarts,
  ru: ruStarts,
  sv: svStarts,
  tr: trStarts,
  uk: ukStarts,
  zh: zhStarts,
};

/** What the demo says in a language, and what its fictional account holds. */
const spoken = (locale: Locale) => ({
  demo: words[locale] as DemoTexts & { unknownReply: string },
  fiction: fictions[locale],
});

export { contract, recording, spoken, starts };
