"use client";

import { ActionIcon, Button, Menu, NumberInput, TextInput } from "@mantine/core";
import {
  IconArrowsExchange,
  IconBell,
  IconBellOff,
  IconCheck,
  IconPlayerSkipForward,
} from "@tabler/icons-react";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useState } from "react";
import { addDays, utc } from "@bragnan/client/calendar";
import { type TileConfig, type TileItem } from "@bragnan/client/pages";
import {
  DUTY_WORDS,
  keyOf,
  looksOf,
  MOST_EACH,
  RHYTHMS,
  rhythmOf,
  taking,
  turnInForm,
  turnNow,
  type PersonLook,
  type Rhythm,
  type Turn,
  type TurnNow,
} from "@bragnan/client/turns";
import {
  mayChange,
  useChangeItem,
  useTellTurns,
  useUpdateTile,
  type ItemChange,
  type Page,
  type PageTile,
} from "@/lib/pages";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { Avatar } from "../Avatar";
import { DateField } from "../DateField";
import { Explained } from "../Explain";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { PeopleField } from "./PeopleField";

/** Whose turn it is to do something, and who comes after. Who may change the page says that it is done, passes or exchanges. */
export function TurnsTile({ page, tile, config }: { page: Page; tile: PageTile; config: TileConfig }) {
  const t = useTranslations("pages.turns");
  const tips = useTranslations("tips.pages");
  const tz = useTimeZone();
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const change = useChangeItem(page.id);
  const back = useUpdateTile(page.id);
  const notify = useNotify();
  /** What the last press of this person did, to take back. */
  const [did, setDid] = useState<{ said: string; before: Turn } | null>(null);
  const now = turnNow(config, today);
  // Everyone who took turns has a closed account, or can no longer open the page.
  if (!now || !config.turn) return <p className="m-0 pt-1 text-sm text-muted">{t("nobodyLeft")}</p>;
  const looks = looksOf(tile.faces);
  const who = now.who;
  const act = (turn: "done" | "skip" | "swap", said: string, other?: TileItem) => {
    const before = config.turn!;
    const body: ItemChange = { tile: tile.id, turn, item: who.id, day: today, with: other?.id };
    change.mutate(body, { onSuccess: () => setDid({ said, before }), onError: notify.error });
  };
  const busy = change.isPending || back.isPending;
  return (
    <div className="flex h-full flex-col gap-3 pt-1">
      <Whose now={now} config={config} today={today} looks={looks} />
      {mayChange(page) && (
        <div className="mt-auto flex flex-col gap-2">
          <div className="flex flex-wrap gap-2">
            {rhythmOf(config) === "done" && (
              <Explained info={tips("turnDone")}>
                <Button
                  size="xs"
                  disabled={busy}
                  leftSection={<IconCheck size={15} aria-hidden="true" />}
                  onClick={() => act("done", t("didDone", { name: who.text }))}
                >
                  {t("done")}
                </Button>
              </Explained>
            )}
            <Explained info={tips("turnSkip")}>
              <Button
                size="xs"
                variant="default"
                disabled={busy}
                leftSection={<IconPlayerSkipForward size={15} aria-hidden="true" />}
                onClick={() => act("skip", t("didSkip", { name: who.text }))}
              >
                {t("skip")}
              </Button>
            </Explained>
            <Menu position="bottom-start" withinPortal>
              <Explained info={tips("turnSwap")}>
                <Menu.Target>
                  <Button
                    size="xs"
                    variant="default"
                    disabled={busy}
                    leftSection={<IconArrowsExchange size={15} aria-hidden="true" />}
                  >
                    {t("swap")}
                  </Button>
                </Menu.Target>
              </Explained>
              <Menu.Dropdown>
                <Menu.Label>{t("with")}</Menu.Label>
                {taking(config)
                  .filter((p) => p !== who)
                  .map((p) => (
                    <Menu.Item
                      key={p.id}
                      leftSection={
                        <Avatar name={p.text} avatar={p.user ? looks.get(p.user) : null} size={22} />
                      }
                      onClick={() => act("swap", t("didSwap", { name: who.text, other: p.text }), p)}
                    >
                      <span dir="auto">{p.text}</span>
                    </Menu.Item>
                  ))}
              </Menu.Dropdown>
            </Menu>
            {tile.told != null && <Told page={page} tile={tile} told={tile.told} />}
          </div>
          <p role="status" className="m-0 flex flex-wrap items-center gap-x-2 text-xs text-muted">
            {did && (
              <>
                <span dir="auto">{did.said}</span>
                <Explained info={tips("turnUndo")}>
                  <Button
                    size="compact-xs"
                    variant="subtle"
                    disabled={busy}
                    onClick={() =>
                      back.mutate(
                        {
                          tile: tile.id,
                          config: { ...config, turn: did.before } as unknown as Record<string, never>,
                        },
                        { onSuccess: () => setDid(null), onError: notify.error },
                      )
                    }
                  >
                    {t("undo")}
                  </Button>
                </Explained>
              </>
            )}
          </p>
        </div>
      )}
      {!mayChange(page) && tile.told != null && (
        <div className="mt-auto flex">
          <Told page={page} tile={tile} told={tile.told} />
        </div>
      )}
    </div>
  );
}

/** Whoever takes part under their account is told of their turns, until they say otherwise, and again when they want. */
function Told({ page, tile, told }: { page: Page; tile: PageTile; told: boolean }) {
  const t = useTranslations("pages.turns");
  const tips = useTranslations("tips.pages");
  const tell = useTellTurns(page.id);
  const notify = useNotify();
  const Icon = told ? IconBell : IconBellOff;
  const on = !told;
  return (
    <Explained
      info={
        <>
          <strong className="block">{t(told ? "quiet" : "tell")}</strong>
          {tips(told ? "turnQuiet" : "turnTell")}
        </>
      }
    >
      <ActionIcon
        size={30}
        variant="default"
        className="ms-auto"
        aria-label={t(told ? "quiet" : "tell")}
        loading={tell.isPending}
        onClick={() =>
          tell.mutate(
            { tile: tile.id, on },
            { onSuccess: () => notify.saved(t(on ? "told" : "untold")), onError: notify.error },
          )
        }
      >
        <Icon size={15} aria-hidden="true" />
      </ActionIcon>
    </Explained>
  );
}

function Whose({
  now,
  config,
  today,
  looks,
}: {
  now: TurnNow;
  config: TileConfig;
  today: string;
  looks: Map<string, PersonLook>;
}) {
  const t = useTranslations("pages.turns");
  const format = useFormatter();
  const day = (d: string) =>
    format.dateTime(utc(d), { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });
  const last = now.until && addDays(now.until, -1);
  const until = now.ahead
    ? t("from", { day: day(now.since!) })
    : last
      ? last === today
        ? t("lastDay")
        : t("until", { day: day(last) })
      : config.turn?.done && t("lastDone", { day: day(config.turn.done) });
  return (
    <>
      <div className="flex items-center gap-3">
        <Avatar name={now.who.text} avatar={now.who.user ? looks.get(now.who.user) : null} size={48} />
        <div className="min-w-0">
          <p
            className="m-0 text-lg font-semibold leading-tight [overflow-wrap:anywhere]"
            data-testid="turn-now"
            dir="auto"
          >
            {now.who.text}
          </p>
          {until && <p className="m-0 mt-0.5 text-[13px] text-muted">{until}</p>}
        </div>
      </div>
      {now.then.length > 0 && (
        <ol className="m-0 flex list-none flex-col gap-1.5 p-0 text-[13px]" aria-label={t("after")}>
          {now.then.map(({ who, day: from }) => (
            <li key={who.id} className="flex items-center gap-2">
              <Avatar name={who.text} avatar={who.user ? looks.get(who.user) : null} size={22} />
              <span className="min-w-0 flex-1 truncate" dir="auto">
                {who.text}
              </span>
              {from && (
                <span className="shrink-0 tabular-nums text-muted">
                  {format.dateTime(utc(from), { day: "numeric", month: "short", timeZone: "UTC" })}
                </span>
              )}
            </li>
          ))}
        </ol>
      )}
    </>
  );
}

/** What there is to do, who does it in which order, how the turn goes on, and whose it is now. */
export function TurnFields({
  page,
  config,
  errors,
  onChange,
}: {
  page: Page;
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.turns");
  const tz = useTimeZone();
  const today = zonedParts(useNow(), tz).date;
  // As it was when the form was opened: until somebody says whose turn it is, it stays that of the same person.
  const [was] = useState(config);
  const people = taking(config);
  const every = rhythmOf(config);
  const { who, since } = turnInForm(config, was, today);
  const say = (said: Partial<Turn>) =>
    onChange({ ...config, turn: { from: since, ...(who && { first: keyOf(who) }), ...said } });
  return (
    <>
      <TextInput
        data-autofocus
        label={t("duty")}
        placeholder={t("dutyHint")}
        maxLength={DUTY_WORDS}
        value={config.text ?? ""}
        error={errors.text}
        onChange={(e) => onChange({ ...config, text: e.currentTarget.value })}
      />
      <PeopleField page={page.id} config={config} was={was} errors={errors} onChange={onChange} />
      <div className="flex flex-wrap items-start gap-3">
        <Select
          className="min-w-44 flex-1"
          label={t("rhythm")}
          allowDeselect={false}
          value={every}
          error={errors.every}
          data={RHYTHMS.map((r) => ({ value: r, label: t(`rhythms.${r}`) }))}
          onChange={(r) => onChange({ ...config, every: r as Rhythm, ...(r === "done" && { each: 1 }) })}
        />
        {every !== "done" && (
          <NumberInput
            className="w-36"
            label={t(`each.${every}`)}
            min={1}
            max={MOST_EACH}
            allowDecimal={false}
            clampBehavior="strict"
            value={config.each ?? 1}
            error={errors.each}
            onChange={(n) => typeof n === "number" && onChange({ ...config, each: n })}
          />
        )}
      </div>
      {who && (
        <div className="flex flex-wrap items-start gap-3">
          <Select
            className="min-w-44 flex-1"
            label={t("now")}
            allowDeselect={false}
            value={keyOf(who)}
            error={errors.turn}
            data={[...new Map(people.map((p) => [keyOf(p), { value: keyOf(p), label: p.text }])).values()]}
            onChange={(key) => key && say({ first: key })}
          />
          {every !== "done" && (
            <div className="min-w-44 flex-1">
              <DateField label={t("since")} value={since} onChange={(day) => day && say({ from: day })} />
            </div>
          )}
        </div>
      )}
    </>
  );
}
