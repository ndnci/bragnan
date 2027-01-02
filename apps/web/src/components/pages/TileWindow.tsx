"use client";

import { NumberInput, SegmentedControl, Textarea, TextInput, UnstyledButton } from "@mantine/core";
import { useLocale, useTranslations } from "next-intl";
import { useId, useState } from "react";
import { frameAddress } from "@bragnan/client/embeds";
import { HOME_SYSTEM_NAMES } from "@bragnan/client/home";
import { keptReady } from "@bragnan/client/kept";
import {
  addable,
  buttonsReady,
  configOf,
  grouped,
  isTileKind,
  LONGEST_TIMER,
  siteAddress,
  DATED,
  SYMBOLLED,
  type TileConfig,
  type TileKind,
} from "@bragnan/client/pages";
import { gaugesReady } from "@bragnan/client/gauge";
import { feedAddress } from "@bragnan/client/news";
import { timelineReady } from "@bragnan/client/timeline";
import { turnsReady } from "@bragnan/client/turns";
import { fold } from "@bragnan/client/table";
import { useApps, useMe } from "@/lib/api";
import { can, offers, type Capability } from "@/lib/access";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useAddTile, useUpdateTile, type Page, type PageTile } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { useTimeZone } from "@/lib/zoned";
import { Alert } from "../Alert";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { localized } from "../panels/apps/text";
import { Select } from "../Select";
import { TimeZoneSelect } from "../TimeZoneSelect";
import { DateField } from "../DateField";
import { ChartFields } from "./ChartTile";
import { CurrencyFields } from "./Currencies";
import { ColourChoice } from "./ColourChoice";
import { usePageData } from "./data";
import { ImageField, LinkFields, PlaceField, SceneField, TableFields, WhenField } from "./fields";
import { FormFields } from "./FormTile";
import { HabitFields } from "./HabitsTile";
import { TurnFields } from "./TurnsTile";
import { GaugeFields } from "./Gauges";
import { QrField } from "./QrTile";
import { FollowField, FollowsField, NamesField, WhereField } from "./FollowFields";
import { AlbumField, ButtonFields, LinesField, MapFields } from "./moreFields";
import { DevicesFields } from "./DevicesTile";
import { HtmlFields, SiteFields } from "./EmbedTiles";
import { MediaFields } from "./MediaTile";
import { NewsFields } from "./NewsTile";
import { SpaceFields } from "./SpaceTile";
import { FileFields, FolderFields } from "./files";
import { TILE_ICONS } from "./meta";
import { Previewed } from "./Preview";
import { SymbolField } from "./Symbolled";
import { TimelineFields } from "./TimelineFields";
import { TileSkeleton } from "./Waiting";
import { PutIn } from "./ValueWindow";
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
  "spending",
  "health",
  "bank",
  "memories",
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
const ROLE: Partial<Record<TileKind, Capability>> = {
  server: "server",
  terminal: "server",
  written: "automations",
};

/** What is sent of a widget. */
interface TileBody {
  title: string;
  colour: string;
  config?: Record<string, never>;
}

/** Something new on a page, or what one of its tiles shows. */
export function TileWindow({ page, tile, onClose }: { page: Page; tile?: PageTile; onClose: () => void }) {
  const t = useTranslations("pages");
  const [kind, setKind] = useState<TileKind | null>(tile && isTileKind(tile.kind) ? tile.kind : null);
  /** What was typed for another kind that suits it less. */
  const [typed, setTyped] = useState<TileConfig>({});
  const title = tile ? t("tile.change") : kind ? t(`kinds.${kind}.name`) : t("tile.add");
  return (
    <FormModal opened onClose={onClose} title={title} size={kind ? "md" : 1080}>
      {kind ? (
        <TileForm
          key={kind}
          page={page}
          tile={tile}
          kind={kind}
          typed={typed}
          onKind={(now, config) => {
            setTyped(config);
            setKind(now);
          }}
          onBack={() => {
            setTyped({});
            setKind(null);
          }}
          onClose={onClose}
        />
      ) : (
        <Kinds page={page} onPick={setKind} onClose={onClose} />
      )}
    </FormModal>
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
  const t = useTranslations("pages");
  const tc = useTranslations();
  const { data: me } = useMe();
  const add = useAddTile();
  const ids = useId();
  const [search, setSearch] = useState("");
  const words = fold(search).split(/\s+/).filter(Boolean);
  const kinds = addable(page.tiles).filter((k) => {
    const part = PART[k];
    const needs = SWITCH[k];
    const role = ROLE[k];
    const also = k === "devices" ? HOME_SYSTEM_NAMES : "";
    const text = fold(`${t(`kinds.${k}.name`)} ${t(`kinds.${k}.about`)} ${also}`);
    return (
      (!part || offers(me, part)) &&
      (!needs || !!me?.features?.includes(needs)) &&
      (!role || can(me?.role, role)) &&
      words.every((w) => text.includes(w))
    );
  });
  const choose = (k: TileKind) =>
    AT_ONCE.includes(k) ? add.mutate({ page: page.id, kind: k }, { onSuccess: onClose }) : onPick(k);
  return (
    <div className="flex flex-col gap-5">
      <TextInput
        data-autofocus
        type="search"
        aria-label={t("tile.search")}
        placeholder={t("tile.search")}
        value={search}
        onChange={(e) => setSearch(e.currentTarget.value)}
      />
      {add.isError && <Alert color="red">{errorMessage(add.error, tc)}</Alert>}
      {kinds.length === 0 && <p className="m-0 text-sm text-muted">{t("tile.noneFound")}</p>}
      {grouped(kinds).map(({ group, kinds: those }) => (
        <section key={group} aria-labelledby={`${ids}-${group}`}>
          <h3 id={`${ids}-${group}`} className="m-0 mb-2 text-[13px] font-medium text-muted">
            {t(`groups.${group}`)}
          </h3>
          <ul className="m-0 grid list-none grid-cols-3 gap-2 p-0 max-lg:grid-cols-2 max-sm:grid-cols-1">
            {those.map((k) => (
              <li key={k}>
                <Previewed kind={k} adding={add.isPending} onAdd={() => choose(k)}>
                  <Kind kind={k} disabled={add.isPending} onPick={() => choose(k)} />
                </Previewed>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <p className="m-0 text-xs text-muted">{t("tile.answers")}</p>
    </div>
  );
}

function Kind({ kind, disabled, onPick }: { kind: TileKind; disabled: boolean; onPick: () => void }) {
  const t = useTranslations("pages.kinds");
  const Icon = TILE_ICONS[kind];
  return (
    <UnstyledButton
      className="flex min-w-0 flex-1 items-start gap-3 rounded-xl p-3"
      disabled={disabled}
      data-reason-shown
      onClick={onPick}
    >
      <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <Icon size={21} stroke={1.6} aria-hidden="true" />
      </span>
      <span className="min-w-0">
        <span className="block text-sm font-medium">{t(`${kind}.name`)}</span>
        <span className="block text-xs text-muted">{t(`${kind}.about`)}</span>
      </span>
    </UnstyledButton>
  );
}

function TileForm({
  page,
  tile,
  kind,
  typed,
  onKind,
  onBack,
  onClose,
}: {
  page: Page;
  tile?: PageTile;
  kind: TileKind;
  typed: TileConfig;
  onKind: (kind: TileKind, config: TileConfig) => void;
  onBack: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("pages.tile");
  const th = useTranslations("pages.written");
  const tc = useTranslations();
  const add = useAddTile();
  const update = useUpdateTile(page.id);
  const mine = useTimeZone();
  const [title, setTitle] = useState(tile?.title ?? "");
  const [colour, setColour] = useState<string | null>(tile?.colour ?? null);
  const [config, setConfig] = useState<TileConfig>(tile ? configOf(tile.config) : typed);
  const { values } = usePageData();
  /** What stays when the time it is before changes. */
  const symbol = config.symbol ? { symbol: config.symbol } : {};
  /** Where what is put in a note goes. */
  const [cursor, setCursor] = useState<number | null>(null);
  const links = config.links ?? [{ name: "", url: "" }];
  const saving = tile ? update : add;
  const written = useWritten(tile, config);
  const errors = { ...fieldErrors(saving.error, tc), ...fieldErrors(written.error, tc) };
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
    (kind === "devices" && !((config.home_id ?? config.connection_id) && config.devices?.length)) ||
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
  const known = [
    "title",
    "text",
    "table_id",
    "view_id",
    "app",
    "zone",
    "place",
    "links",
    "day",
    "minutes",
    "symbol",
    "file_id",
    "values",
    "gauges",
    "fields",
    "button",
    "follows",
    "where",
    "place_value",
    "day_value",
    "currency",
    "into",
    "amount",
    "amount_value",
    "places",
    "way",
    "items",
    "with",
    "every",
    "each",
    "turn",
    "buttons",
    "folder_id",
    "steps",
    "day_field",
    "what_field",
    "note_field",
    "url",
    "html",
    "feeds",
    "connection_id",
    "home_id",
    "devices",
    "automation_id",
    "asks",
    "hours",
    "time",
    "days",
    "monthly_budget_micros",
    "space_id",
    "thread_id",
    "group_by",
    "split_by",
    "against",
  ].some((f) => errors[f]);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={async (e) => {
        e.preventDefault();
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
        let body: TileBody = {
          title: title.trim(),
          colour: colour ?? "",
          config: sent as Record<string, never>,
        };
        if (kind === "written" && written.others) body = { title: body.title, colour: body.colour };
        else if (kind === "written" && !written.mine) {
          const id = await written.save(title).catch(() => null);
          if (!id) return;
          body.config = { automation_id: id } as unknown as Record<string, never>;
        }
        if (tile) update.mutate({ tile: tile.id, ...body }, { onSuccess: onClose });
        else add.mutate({ page: page.id, kind, ...body }, { onSuccess: onClose });
      }}
    >
      {kind === "note" && (
        <div className="flex flex-col gap-2">
          <Textarea
            data-autofocus
            label={t("note")}
            description={t("noteAbout")}
            autosize
            minRows={6}
            maxRows={16}
            maxLength={NOTE}
            value={config.text ?? ""}
            error={errors.text}
            onChange={(e) => {
              setConfig({ text: e.currentTarget.value });
              setCursor(e.currentTarget.selectionStart);
            }}
            onSelect={(e) => setCursor(e.currentTarget.selectionStart)}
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
        </div>
      )}
      {kind === "values" && (
        <>
          <NamesField
            page={page}
            names={config.values ?? []}
            error={errors.values}
            onChange={(names) =>
              setConfig({ values: names, gauges: config.gauges?.filter((g) => names.includes(g.value)) })
            }
          />
          <GaugeFields
            page={page}
            config={config}
            error={errors.gauges}
            onChange={(gauges) => setConfig({ ...config, gauges })}
          />
        </>
      )}
      {kind === "form" && <FormFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "qr" && <QrField config={config} error={errors.text} onChange={setConfig} />}
      {kind === "answer" && (
        <FollowsField
          names={config.follows ?? []}
          error={errors.follows}
          onChange={(follows) => setConfig({ ...config, follows })}
        />
      )}
      {kind === "table" && <TableFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "table" && config.table_id && (
        <WhereField
          table={config.table_id}
          where={config.where ?? []}
          error={errors.where}
          onChange={(where) => setConfig({ ...config, where: where.length ? where : undefined })}
        />
      )}
      {kind === "chart" && <ChartFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "app" && <AppField config={config} error={errors.app} onChange={setConfig} />}
      {kind === "clock" && (
        <TimeZoneSelect
          label={t("zone")}
          description={t("zoneAbout")}
          value={config.zone ?? mine}
          error={errors.zone}
          onChange={(zone) => setConfig({ ...symbol, ...(zone !== mine && { zone }) })}
        />
      )}
      {kind === "weather" && (
        <>
          <FollowField
            page={page}
            kind="place"
            name={config.place_value}
            error={errors.place_value}
            onChange={(name) =>
              setConfig({
                ...(name !== undefined && { place_value: name }),
                ...(config.unit && { unit: config.unit }),
              })
            }
          >
            <PlaceField config={config} error={errors.place} onChange={setConfig} />
          </FollowField>
          <SegmentedControl
            className="self-start"
            size="xs"
            aria-label={t("unit")}
            value={config.unit ?? "celsius"}
            data={[
              { value: "celsius", label: t("celsius") },
              { value: "fahrenheit", label: t("fahrenheit") },
            ]}
            onChange={(unit) =>
              setConfig(({ unit: _, ...rest }) => (unit === "fahrenheit" ? { ...rest, unit } : rest))
            }
          />
        </>
      )}
      {kind === "currencies" && (
        <CurrencyFields page={page} config={config} errors={errors} onChange={setConfig} />
      )}
      {kind === "links" && (
        <LinkFields links={links} error={errors.links} onChange={(now) => setConfig({ links: now })} />
      )}
      {kind === "countdown" && (
        <FollowField
          page={page}
          kind="date"
          name={config.day_value}
          error={errors.day_value}
          onChange={(name) => setConfig({ ...symbol, ...(name !== undefined && { day_value: name }) })}
        >
          <DateField
            label={t("day")}
            description={t("dayAbout")}
            value={config.day ?? ""}
            error={errors.day}
            onChange={(day) => setConfig({ ...symbol, ...(day && { day }) })}
          />
        </FollowField>
      )}
      {kind === "timer" && (
        <NumberInput
          data-autofocus
          label={t("minutes")}
          min={1}
          max={LONGEST_TIMER}
          allowDecimal={false}
          clampBehavior="strict"
          value={config.minutes ?? 25}
          error={errors.minutes}
          onChange={(n) => setConfig({ ...symbol, ...(typeof n === "number" && { minutes: n }) })}
        />
      )}
      {SYMBOLLED.includes(kind) && <SymbolField kind={kind} config={config} onChange={setConfig} />}
      {DATED.includes(kind) && <WhenField kind={kind} config={config} onChange={setConfig} />}
      {kind === "map" && <MapFields page={page} config={config} errors={errors} onChange={setConfig} />}
      {kind === "timeline" && <TimelineFields config={config} errors={errors} onChange={setConfig} />}
      {(kind === "checklist" || kind === "poll") && (
        <LinesField kind={kind} config={config} errors={errors} onChange={setConfig} />
      )}
      {kind === "habits" && <HabitFields config={config} error={errors.items} onChange={setConfig} />}
      {kind === "turns" && <TurnFields page={page} config={config} errors={errors} onChange={setConfig} />}
      {kind === "buttons" && (
        <ButtonFields
          page={page}
          buttons={config.buttons}
          error={errors.buttons}
          onChange={(buttons) => setConfig({ buttons })}
        />
      )}
      {kind === "album" && <AlbumField id={config.folder_id} error={errors.folder_id} onChange={setConfig} />}
      {kind === "media" && <MediaFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "site" && (
        <SiteFields config={config} errors={errors} onChange={setConfig} onKind={tile ? undefined : onKind} />
      )}
      {kind === "news" && <NewsFields config={config} error={errors.feeds} onChange={setConfig} />}
      {kind === "devices" && <DevicesFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "written" &&
        (written.others ? (
          <p className="m-0 text-sm text-muted">{th("others")}</p>
        ) : written.waiting ? (
          <TileSkeleton kind="written" />
        ) : (
          <WrittenFields
            draft={written.draft}
            own={written.own}
            mine={written.mine}
            config={config}
            errors={errors}
            onDraft={written.setDraft}
            onMine={written.setMine}
            onConfig={setConfig}
          />
        ))}
      {kind === "space" && <SpaceFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "html" && (
        <HtmlFields config={config} errors={errors} onChange={setConfig} onKind={tile ? undefined : onKind} />
      )}
      {kind === "folder" && <FolderFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "file" && <FileFields config={config} errors={errors} onChange={setConfig} />}
      {kind === "scene" && <SceneField id={config.file_id} error={errors.file_id} onChange={setConfig} />}
      {kind === "image" && <ImageField id={config.file_id} error={errors.file_id} onChange={setConfig} />}
      <TextInput
        label={t("title")}
        description={t("titleAbout")}
        maxLength={120}
        value={title}
        error={errors.title}
        onChange={(e) => setTitle(e.currentTarget.value)}
      />
      {title.trim() !== "" && (
        <PutIn
          values={values}
          onPut={({ name }) => setTitle((was) => `${was.trimEnd()} {{${name}}}`.slice(0, 120))}
        />
      )}
      <ColourChoice label={t("colour")} colour={colour} onChange={setColour} />
      {(saving.error ?? written.error) && !known && (
        <Alert color="red">{errorMessage(saving.error ?? written.error, tc)}</Alert>
      )}
      <FormActions onCancel={tile ? onClose : onBack}>
        <SubmitButton disabled={lacks} loading={saving.isPending || written.saving}>
          {tile ? tc("common.save") : t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function AppField({
  config,
  error,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const locale = useLocale();
  const go = useUi((s) => s.go);
  const apps = useApps();
  const withScreen = (apps.data?.apps ?? []).filter((a) => {
    const now = a.versions.find((v) => v.checksum === a.installed?.checksum);
    return now?.has_page || now?.ui_entry;
  });
  return (
    <Select
      data-autofocus
      label={t("app")}
      description={t("appAbout")}
      placeholder={t("appChoose")}
      nothingFoundMessage={t("noApp")}
      allowDeselect={false}
      value={config.app ?? null}
      error={error}
      data={withScreen.map((a) => ({
        value: a.app_id,
        label: localized(a.name, locale),
        hint: a.description ? localized(a.description, locale) : undefined,
      }))}
      actions={[{ label: t("moreApps"), run: () => go({ panel: "apps" }) }]}
      onChange={(app) => onChange(app ? { app } : {})}
    />
  );
}
