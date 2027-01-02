/** Something new on a page, or what one of its widgets shows (ADR-0260): the same kinds and fields as on the web. */
import { useMemo, useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { frameAddress } from "@bragnan/client/embeds";
import { HOME_SYSTEM_NAMES } from "@bragnan/client/home";
import { keptReady } from "@bragnan/client/kept";
import {
  addable,
  buttonsReady,
  configOf,
  grouped,
  isTileKind,
  siteAddress,
  DATED,
  SYMBOLLED,
  type TileConfig,
  type TileKind,
} from "@bragnan/client/pages";
import { fold } from "@bragnan/client/table";
import { gaugesReady } from "@bragnan/client/gauge";
import { feedAddress } from "@bragnan/client/news";
import { timelineReady } from "@bragnan/client/timeline";
import { turnsReady } from "@bragnan/client/turns";
import { cityOf, deviceZone } from "@bragnan/client/timeZone";
import { unwrap } from "@bragnan/sdk";
import { useSaveTile, type Page, type PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Button, Field, IconButton, Label, Note, Notice, Screen } from "../kit";
import { Pick } from "../Pick";
import { mix, useTheme } from "../theme";
import { Text, TextInput } from "../Text";
import { CurrencyFields } from "./Currencies";
import { usePageData } from "./data";
import {
  DayField,
  DegreesField,
  ImageField,
  LinkFields,
  MinutesField,
  PlaceField,
  SceneField,
  TableFields,
  WhenField,
  type Part,
} from "./fields";
import { FollowField, FollowsField, NamesField, WhereField } from "./FollowFields";
import { ChartFields } from "./Chart";
import { HtmlFields, SiteFields } from "./Embeds";
import { FormFields } from "./FormTile";
import { GaugeFields } from "./Gauges";
import { DevicesFields } from "./DevicesTile";
import { HabitFields } from "./HabitsTile";
import { QrField } from "./QrTile";
import { MediaFields } from "./MediaTile";
import { NewsFields } from "./NewsTile";
import { SpaceFields } from "./SpaceTile";
import { AlbumField, ButtonFields, LinesField, MapFields } from "./moreFields";
import { ColourChoice, localized, TILE_ICONS, useInstalled } from "./looks";
import { Preview } from "./Preview";
import { SymbolField } from "./Symbolled";
import { TimelineFields } from "./TimelineFields";
import { FileFields, FolderFields } from "./files";
import { TurnFields } from "./TurnsTile";
import { PutIn } from "./ValueForm";
import { useWritten, WrittenFields } from "./WrittenTile";

/** The words of a note at most (`MAX_NOTE`). */
const NOTE = 10_000;
/** Those that show what the person has, with nothing to choose: added at once. */
const AT_ONCE: readonly TileKind[] = [
  "inbox",
  "automations",
  "brief",
  "ask",
  "requests",
  "files",
  "mail",
  "reminders",
  "birthdays",
  "goals",
  "month",
  "memories",
  "spending",
  "health",
  "bank",
  "server",
  "terminal",
];
/** The part of the app each is about: without it, it is not offered. */
const PART: Partial<Record<TileKind, string>> = {
  table: "tables",
  form: "tables",
  chart: "tables",
  app: "apps",
  agenda: "calendar",
  tasks: "tasks",
  automations: "automations",
  month: "calendar",
};
/** The switch of the instance each needs. */
const SWITCH: Partial<Record<TileKind, string>> = {
  goals: "goals",
  weather: "weather",
  news: "news",
  brief: "morning_brief",
  written: "kept_texts",
  space: "space_threads",
  currencies: "currency_rates",
  health: "health_data",
  bank: "bank_accounts",
  terminal: "server_terminal",
  site: "page_embeds",
  html: "page_embeds",
};
/** What the role of the person must allow. */
const ROLE: Partial<Record<TileKind, string>> = {
  server: "server",
  terminal: "server",
  written: "automations",
};
/** The parts that are always there when the instance does not name them. */
const NAMED = ["tables"];

export function TileForm({
  page,
  tile,
  onClose,
}: {
  page: Page;
  /** Without it, a new one. */
  tile?: PageTile;
  onClose: () => void;
}) {
  const [kind, setKind] = useState<TileKind | null>(tile && isTileKind(tile.kind) ? tile.kind : null);
  return kind ? (
    <Fields page={page} tile={tile} kind={kind} onBack={() => setKind(null)} onClose={onClose} />
  ) : (
    <Kinds page={page} onPick={setKind} onClose={onClose} />
  );
}

function Kinds({
  page,
  onPick,
  onClose,
}: {
  page: Page;
  onPick: (kind: TileKind) => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.pages");
  const tc = useTranslations("common");
  const theme = useTheme();
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const add = useSaveTile();
  const [search, setSearch] = useState("");
  /** The one whose example is on screen. */
  const [seen, setSeen] = useState<TileKind | null>(null);
  const words = fold(search).split(/\s+/).filter(Boolean);
  /** The message box is on the home screen of the phone, one press away: that is where this one leads. */
  const aboutOf = (k: TileKind) => t(k === "ask" ? "phone.ask" : `kinds.${k}.about`);
  const kinds = addable(page.tiles).filter((k) => {
    const part = PART[k];
    const here = !part || !NAMED.includes(part) || !!me.data?.features?.includes(part);
    const needs = SWITCH[k];
    const role = ROLE[k];
    if (role && !me.data?.role.capabilities.some((c) => c === role)) return false;
    const also = k === "devices" ? HOME_SYSTEM_NAMES : "";
    const text = fold(`${t(`kinds.${k}.name`)} ${aboutOf(k)} ${also}`);
    return here && (!needs || !!me.data?.features?.includes(needs)) && words.every((w) => text.includes(w));
  });
  const choose = (k: TileKind) =>
    AT_ONCE.includes(k) ? add.mutate({ page: page.id, kind: k }, { onSuccess: onClose }) : onPick(k);
  return (
    <Screen>
      <TextInput
        value={search}
        onChangeText={setSearch}
        placeholder={t("tile.search")}
        accessibilityLabel={t("tile.search")}
        placeholderTextColor={theme.muted}
        style={[
          styles.search,
          { color: theme.text, borderColor: theme.line, backgroundColor: theme.surface },
        ]}
      />
      {add.isError && <Notice tone="danger">{failure(add.error)}</Notice>}
      {kinds.length === 0 && <Note>{t("tile.noneFound")}</Note>}
      {grouped(kinds).map(({ group, kinds: those }) => (
        <View key={group} style={styles.group}>
          <Text accessibilityRole="header" style={[styles.heading, { color: theme.muted }]}>
            {t(`groups.${group}`)}
          </Text>
          {those.map((k) => (
            <View key={k} style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={`${t(`kinds.${k}.name`)}. ${aboutOf(k)}`}
                disabled={add.isPending}
                onPress={() => choose(k)}
                style={({ pressed }) => [styles.kind, pressed && { opacity: 0.6 }]}
              >
                <View style={[styles.mark, { backgroundColor: mix(theme.accent, theme.surface, 0.14) }]}>
                  <Icon name={TILE_ICONS[k]} color={theme.accent} size={21} />
                </View>
                <View style={styles.said}>
                  <Text style={[styles.name, { color: theme.text }]}>{t(`kinds.${k}.name`)}</Text>
                  <Note>{aboutOf(k)}</Note>
                </View>
              </Pressable>
              <IconButton
                icon="eye"
                label={t("preview.see", { name: t(`kinds.${k}.name`) })}
                onPress={() => setSeen(k)}
              />
            </View>
          ))}
        </View>
      ))}
      {seen && (
        <Preview
          kind={seen}
          onClose={() => setSeen(null)}
          onAdd={() => {
            setSeen(null);
            choose(seen);
          }}
        />
      )}
      <Note>{t("tile.answers")}</Note>
      <Actions>
        <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
      </Actions>
    </Screen>
  );
}

function Fields({
  page,
  tile,
  kind,
  onBack,
  onClose,
}: {
  page: Page;
  tile?: PageTile;
  kind: TileKind;
  onBack: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.pages.tile");
  const tc = useTranslations("common");
  const theme = useTheme();
  const failure = useFailure();
  const save = useSaveTile();
  const [title, setTitle] = useState(tile?.title ?? "");
  const [colour, setColour] = useState<string | null>(tile?.colour ?? null);
  const [config, setConfig] = useState<TileConfig>(configOf(tile?.config));
  const { values } = usePageData();
  const written = useWritten(tile, config);
  /** What stays when the time it is before changes. */
  const symbol = config.symbol ? { symbol: config.symbol } : {};
  /** Where what is put in a note goes. */
  const [cursor, setCursor] = useState<number | null>(null);
  const links = config.links ?? [{ name: "", url: "" }];
  const lacks =
    ((kind === "table" || kind === "chart" || kind === "form") && !config.table_id) ||
    (kind === "app" && !config.app) ||
    ((kind === "note" || kind === "qr") && !config.text?.trim()) ||
    (kind === "weather" && !config.place && !config.place_value) ||
    (kind === "values" && (!config.values?.length || !gaugesReady(config.gauges))) ||
    (kind === "currencies" && (!config.into?.length || config.amount_value === "")) ||
    (kind === "links" && !links.some((l) => siteAddress(l.url))) ||
    (kind === "countdown" && !config.day && !config.day_value) ||
    ((kind === "image" || kind === "scene") && !config.file_id) ||
    (kind === "media" && !config.file_id && !siteAddress(config.url ?? "")) ||
    (kind === "site" && !frameAddress(config.url ?? "")) ||
    (kind === "news" && !config.feeds?.some((f) => feedAddress(f))) ||
    (kind === "space" && !config.space_id) ||
    (kind === "devices" && !config.devices?.length) ||
    (kind === "written" &&
      !written.others &&
      (written.waiting || (written.mine ? !config.automation_id : !keptReady(written.draft)))) ||
    (kind === "html" && !config.html?.trim()) ||
    (kind === "map" && !config.places?.length && !config.values?.length && !config.me) ||
    (kind === "timeline" && !timelineReady(config)) ||
    (kind === "poll" && (!config.text?.trim() || (config.items?.length ?? 0) < 2)) ||
    (kind === "habits" && !config.items?.some((i) => i.text.trim())) ||
    (kind === "turns" && !turnsReady(config)) ||
    (kind === "buttons" && !buttonsReady(config.buttons)) ||
    (kind === "album" && !config.folder_id) ||
    (kind === "file" && !config.file_id && !config.folder_id);
  const sent =
    kind === "links"
      ? {
          links: links.flatMap((l) => {
            const url = siteAddress(l.url);
            return url ? [{ name: l.name.trim(), url }] : [];
          }),
        }
      : kind === "media" && config.url
        ? { url: siteAddress(config.url) }
        : kind === "site"
          ? // Whoever types the address of a site wants to see it.
            { url: frameAddress(config.url ?? ""), outside: true }
          : kind === "news"
            ? // And whoever chooses sites wants to read them.
              { feeds: config.feeds?.filter((f) => f.trim()), outside: true }
            : kind === "html"
              ? { html: config.html, outside: config.outside === true }
              : kind === "habits"
                ? { items: config.items?.filter((i) => i.text.trim()) }
                : config;
  const keep = async () => {
    const looks = { title: title.trim(), colour: colour ?? "" };
    let shown: object | undefined = sent;
    if (kind === "written" && written.others) shown = undefined;
    else if (kind === "written" && !written.mine) {
      const id = await written.save(title).catch(() => null);
      if (!id) return;
      shown = { automation_id: id };
    }
    save.mutate(
      {
        page: page.id,
        ...(tile ? { tile: tile.id } : { kind }),
        ...looks,
        // The document of the API says that it is any object, which its types cannot.
        ...(shown && { config: shown as Record<string, never> }),
      },
      { onSuccess: onClose },
    );
  };
  return (
    <Screen>
      {kind === "note" && (
        <View style={styles.field}>
          <Label>{t("note")}</Label>
          <Note>{t("noteAbout")}</Note>
          <TextInput
            multiline
            textAlignVertical="top"
            accessibilityLabel={t("note")}
            maxLength={NOTE}
            value={config.text ?? ""}
            onChangeText={(text) => setConfig({ text })}
            onSelectionChange={(e) => setCursor(e.nativeEvent.selection.end)}
            style={[
              styles.search,
              styles.long,
              { color: theme.text, borderColor: theme.line, backgroundColor: theme.surface },
            ]}
          />
          <PutIn
            values={values}
            onPut={({ name }) => {
              const text = config.text ?? "";
              const at = Math.min(cursor ?? text.length, text.length);
              const put = `{{${name}}}`;
              setConfig({ text: `${text.slice(0, at)}${put}${text.slice(at)}`.slice(0, NOTE) });
              setCursor(at + put.length);
            }}
          />
        </View>
      )}
      {kind === "values" && (
        <>
          <NamesField
            page={page}
            names={config.values ?? []}
            onChange={(names) =>
              setConfig({ values: names, gauges: config.gauges?.filter((g) => names.includes(g.value)) })
            }
          />
          <GaugeFields page={page} config={config} onChange={(gauges) => setConfig({ ...config, gauges })} />
        </>
      )}
      {kind === "form" && <FormFields config={config} onChange={setConfig} />}
      {kind === "qr" && <QrField config={config} onChange={setConfig} />}
      {kind === "answer" && (
        <FollowsField
          names={config.follows ?? []}
          onChange={(follows) => setConfig({ ...config, follows })}
        />
      )}
      {kind === "table" && <TableFields config={config} onChange={setConfig} />}
      {kind === "table" && config.table_id && (
        <WhereField
          table={config.table_id}
          where={config.where ?? []}
          onChange={(where) => setConfig({ ...config, where: where.length ? where : undefined })}
        />
      )}
      {kind === "chart" && <ChartFields config={config} onChange={setConfig} />}
      {kind === "app" && <AppField config={config} onChange={setConfig} />}
      {kind === "clock" && <ZoneField config={config} onChange={(now) => setConfig({ ...symbol, ...now })} />}
      {kind === "weather" && (
        <>
          <FollowField
            page={page}
            kind="place"
            name={config.place_value}
            onChange={(name) =>
              setConfig({
                ...(name !== undefined && { place_value: name }),
                ...(config.unit && { unit: config.unit }),
              })
            }
          >
            <PlaceField config={config} onChange={setConfig} />
          </FollowField>
          <DegreesField config={config} onChange={setConfig} />
        </>
      )}
      {kind === "currencies" && <CurrencyFields page={page} config={config} onChange={setConfig} />}
      {kind === "links" && <LinkFields links={links} onChange={(now) => setConfig({ links: now })} />}
      {kind === "countdown" && (
        <FollowField
          page={page}
          kind="date"
          name={config.day_value}
          onChange={(name) => setConfig({ ...symbol, ...(name !== undefined && { day_value: name }) })}
        >
          <DayField config={config} onChange={(now) => setConfig({ ...symbol, ...now })} />
        </FollowField>
      )}
      {kind === "timer" && (
        <MinutesField config={config} onChange={(now) => setConfig({ ...symbol, ...now })} />
      )}
      {SYMBOLLED.includes(kind) && <SymbolField kind={kind} config={config} onChange={setConfig} />}
      {DATED.includes(kind) && <WhenField kind={kind} config={config} onChange={setConfig} />}
      {kind === "map" && <MapFields config={config} onChange={setConfig} />}
      {kind === "timeline" && <TimelineFields config={config} onChange={setConfig} />}
      {(kind === "checklist" || kind === "poll") && (
        <LinesField kind={kind} config={config} onChange={setConfig} />
      )}
      {kind === "habits" && <HabitFields config={config} onChange={setConfig} />}
      {kind === "turns" && <TurnFields page={page} config={config} onChange={setConfig} />}
      {kind === "buttons" && <ButtonFields page={page} config={config} onChange={setConfig} />}
      {kind === "album" && <AlbumField config={config} onChange={setConfig} />}
      {kind === "media" && <MediaFields config={config} onChange={setConfig} />}
      {kind === "site" && <SiteFields config={config} onChange={setConfig} />}
      {kind === "news" && <NewsFields config={config} onChange={setConfig} />}
      {kind === "devices" && <DevicesFields config={config} onChange={setConfig} />}
      {kind === "written" && <WrittenFields written={written} config={config} onChange={setConfig} />}
      {kind === "space" && <SpaceFields config={config} onChange={setConfig} />}
      {kind === "html" && <HtmlFields config={config} onChange={setConfig} />}
      {kind === "scene" && <SceneField config={config} onChange={setConfig} />}
      {kind === "image" && <ImageField config={config} onChange={setConfig} />}
      {kind === "folder" && <FolderFields config={config} onChange={setConfig} />}
      {kind === "file" && <FileFields config={config} onChange={setConfig} />}
      <Field label={t("title")} value={title} maxLength={120} onChangeText={setTitle} />
      <Note>{t("titleAbout")}</Note>
      {title.trim() !== "" && (
        <PutIn
          values={values}
          onPut={({ name }) => setTitle((was) => `${was.trimEnd()} {{${name}}}`.slice(0, 120))}
        />
      )}
      <ColourChoice label={t("colour")} colour={colour} onChange={setColour} />
      {(save.error ?? written.error) && <Notice tone="danger">{failure(save.error ?? written.error)}</Notice>}
      <Actions>
        <Button kind="neutral" label={tc("cancel")} onPress={tile ? onClose : onBack} />
        <Button
          label={tile ? tc("save") : t("add")}
          disabled={lacks}
          busy={save.isPending || written.saving}
          onPress={() => void keep()}
        />
      </Actions>
    </Screen>
  );
}

function AppField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  const locale = useLocale();
  const apps = useInstalled();
  const withScreen = (apps.data?.apps ?? []).filter((a) => {
    const now = a.versions.find((v) => v.checksum === a.installed?.checksum);
    return now?.has_page || now?.ui_entry;
  });
  return (
    <View style={styles.field}>
      <Label>{t("app")}</Label>
      <Pick
        label={t("app")}
        options={withScreen.map((a) => ({
          value: a.app_id,
          label: localized(a.name as Record<string, string>, locale),
        }))}
        chosen={config.app ? [config.app] : []}
        onChange={([one]) => onChange(one ? { app: one } : {})}
      />
      <Note>{t("appAbout")}</Note>
    </View>
  );
}

function ZoneField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  const mine = deviceZone() ?? "UTC";
  // Some phones do not say which ones they know: the one that was chosen on the web stays.
  const zones = useMemo(() => {
    const known = typeof Intl.supportedValuesOf === "function" ? Intl.supportedValuesOf("timeZone") : [];
    return [...new Set([mine, ...(config.zone ? [config.zone] : []), ...known])];
  }, [mine, config.zone]);
  return (
    <View style={styles.field}>
      <Label>{t("zone")}</Label>
      <Pick
        label={t("zone")}
        options={zones.map((z) => ({ value: z, label: cityOf(z), note: z }))}
        chosen={[config.zone ?? mine]}
        onChange={([one]) => onChange(!one || one === mine ? {} : { zone: one })}
      />
      <Note>{t("zoneAbout")}</Note>
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  search: { minHeight: 46, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
  long: { minHeight: 150, paddingVertical: 10, lineHeight: 23 },
  group: { gap: 8 },
  heading: { fontSize: 13, lineHeight: 18, fontWeight: "500", marginTop: 6 },
  card: { flexDirection: "row", alignItems: "center", borderWidth: 1, borderRadius: 14, paddingEnd: 6 },
  kind: { flex: 1, flexDirection: "row", alignItems: "center", gap: 12, padding: 12 },
  mark: { width: 40, height: 40, borderRadius: 12, alignItems: "center", justifyContent: "center" },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
});
