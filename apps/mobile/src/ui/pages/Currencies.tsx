/** An amount in other currencies (ADR-0288), with the rates of the European Central Bank, as on the web. */
import { useMemo, useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { utc } from "@bragnan/client/calendar";
import { capital } from "@bragnan/client/capital";
import {
  converted,
  MOST_AMOUNT,
  MOST_INTO,
  RATED,
  USUAL_AMOUNT,
  type TileConfig,
} from "@bragnan/client/pages";
import { unwrap } from "@bragnan/sdk";
import type { Page } from "@/pages";
import { useApi, useApp } from "@/state";
import { Field, Label, LinkText, Note } from "../kit";
import { Pick, type PickOption } from "../Pick";
import { TileSkeleton } from "./Waiting";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { usePageData } from "./data";
import type { Part } from "./fields";
import { FollowField } from "./FollowFields";
import { Failed } from "./parts";

/** Published once a day: read again when a page is opened later. */
const RATES_READ_MS = 60 * 60_000;
const SOURCE = "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/";

/** The currencies whose rate is known, by name. */
function useRated(): PickOption[] {
  const locale = useLocale();
  return useMemo(() => {
    // Some phones do not have the names of the currencies: their codes say enough.
    let nameOf = (code: string) => code;
    try {
      const names = new Intl.DisplayNames([locale], { type: "currency" });
      nameOf = (code) => capital(names.of(code) ?? code, locale);
    } catch {
      // Their codes, then.
    }
    return RATED.map((code) => {
      const name = nameOf(code);
      return { value: code, label: name, note: name === code ? undefined : code };
    }).sort((a, b) => a.label.localeCompare(b.label, locale));
  }, [locale]);
}

/** What was typed as an amount, with a comma or a point; `null` when it is not one. */
function amountOf(typed: string): number | null {
  const n = Number(typed.trim().replace(/\s/g, "").replace(",", "."));
  return typed.trim() !== "" && Number.isFinite(n) && n >= 0 && n <= MOST_AMOUNT ? n : null;
}

export function CurrenciesTile({ config }: { config: TileConfig }) {
  const t = useTranslations("shared.pages.rates");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const options = useRated();
  const { values, change } = usePageData();
  const { currency = "EUR", into = [] } = config;
  // Tried out in the widget: the page keeps what its settings say.
  const [typed, setTyped] = useState<string | null>(null);
  const [from, setFrom] = useState(currency);
  const rates = useQuery({
    queryKey: ["currency-rates", instance?.id],
    staleTime: RATES_READ_MS,
    queryFn: () => unwrap(api.GET("/api/v1/rates")),
  });
  if (rates.isError && !rates.data) return <Failed error={rates.error} />;
  if (!rates.data) return <TileSkeleton kind="currencies" />;
  const { day, per_euro } = rates.data;
  const all = [currency, ...into];
  const source = all.includes(from) ? from : currency;
  const shared = values.find((v) => v.name === config.amount_value);
  const followed = typeof shared?.value === "number" ? shared.value : null;
  const amount = (typed === null ? null : amountOf(typed)) ?? followed ?? config.amount ?? USUAL_AMOUNT;
  return (
    <View style={styles.all}>
      <Field
        label={t("amount")}
        inputMode="decimal"
        value={typed ?? String(amount)}
        onChangeText={(text) => {
          setTyped(text);
          const n = amountOf(text);
          // Of the data that others follow: they all change.
          if (n !== null && shared && change && !shared.source && shared.access !== "see")
            change(shared.id, n);
        }}
        onBlur={() => followed !== null && setTyped(null)}
      />
      <Pick
        label={t("from")}
        options={options.filter((o) => all.includes(o.value))}
        chosen={[source]}
        onChange={([code]) => code && setFrom(code)}
      />
      {all
        .filter((code) => code !== source)
        .map((code) => {
          const worth = converted(amount, source, code, per_euro);
          const name = options.find((o) => o.value === code)?.label ?? code;
          const said = worth === null ? "–" : format.number(worth, { style: "currency", currency: code });
          return (
            <View key={code} accessible accessibilityLabel={`${name}: ${said}`} style={styles.line}>
              <View style={styles.name}>
                <Note>{name}</Note>
              </View>
              <Text style={[styles.worth, { color: theme.text }]}>{said}</Text>
            </View>
          );
        })}
      <LinkText
        label={t("source", { day: format.dateTime(utc(day), { dateStyle: "medium", timeZone: "UTC" }) })}
        onPress={() => void Linking.openURL(SOURCE).catch(() => undefined)}
      />
    </View>
  );
}

/** Which amount, and in which currencies. */
export function CurrencyFields({ page, config, onChange }: Part & { page: Page }) {
  const t = useTranslations("shared.pages.rates");
  const options = useRated();
  const { currency = "EUR", into = [] } = config;
  const [typed, setTyped] = useState(String(config.amount ?? USUAL_AMOUNT));
  return (
    <>
      <FollowField
        page={page}
        kind="number"
        name={config.amount_value}
        onChange={(name) =>
          onChange({ currency, into, ...(name === undefined ? {} : { amount_value: name }) })
        }
      >
        <Field
          label={t("amount")}
          inputMode="decimal"
          value={typed}
          onChangeText={(text) => {
            setTyped(text);
            const amount = amountOf(text);
            onChange({ currency, into, ...(amount !== null && { amount }) });
          }}
        />
        <Note>{t("amountAbout")}</Note>
      </FollowField>
      <View style={styles.field}>
        <Label>{t("from")}</Label>
        <Pick
          label={t("from")}
          options={options}
          chosen={[currency]}
          onChange={([code]) =>
            code && onChange({ ...config, currency: code, into: into.filter((c) => c !== code) })
          }
        />
      </View>
      <View style={styles.field}>
        <Label>{t("into")}</Label>
        <Note>{t("intoAbout")}</Note>
        <Pick
          many
          label={t("into")}
          options={options.filter((o) => o.value !== currency)}
          chosen={into}
          onChange={(codes) => onChange({ ...config, into: codes.slice(0, MOST_INTO) })}
        />
      </View>
    </>
  );
}

const styles = StyleSheet.create({
  all: { gap: 12 },
  field: { gap: 6 },
  line: { flexDirection: "row", alignItems: "baseline", gap: 12 },
  name: { flexShrink: 1, flexGrow: 1 },
  worth: { flexShrink: 1, fontSize: 17, lineHeight: 23, fontWeight: "600", textAlign: "right" },
});
