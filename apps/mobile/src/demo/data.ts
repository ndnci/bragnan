/** What the demo answers from (ADR-0129). It is large: only `openDemo` loads it, when somebody asks. */
import recording from "demo-recording";
import type { DemoTexts, Fiction } from "@bragnan/demo/engine";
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
import words from "@bragnan/i18n/messages/shared/mobile-demo.json";
import contract from "@bragnan/sdk/openapi.json";

const fictions: Record<Locale, Fiction> = {
  ...{ ar, az, da, de, en, es, fi, fr, hi, hy, it },
  ...{ ja, ka, ko, nb, nl, pt, ru, sv, tr, uk, zh },
};

/** What the demo says in a language, and what its fictional account holds. */
const spoken = (locale: Locale) => ({
  demo: words[locale] as DemoTexts & { unknownReply: string },
  fiction: fictions[locale],
});

export { contract, recording, spoken };
