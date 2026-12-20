"use client";

import { Accordion, Alert, Tabs, Timeline } from "@mantine/core";
import type {
  AccordionView,
  BoardView,
  Branch,
  CalendarView,
  CalloutView,
  CardsView,
  DiffView,
  ProsConsView,
  SourcesView,
  StepsView,
  TabsView,
  TimelineView,
  Tone,
  TreeView,
} from "@bragnan/client/views";
import { diffLines } from "@bragnan/client/diff";
import { siteOf } from "@bragnan/client/views";
import {
  IconAlertTriangle,
  IconBulb,
  IconCheck,
  IconCircleCheck,
  IconExternalLink,
  IconInfoCircle,
  IconMinus,
  IconPlus,
  IconUrgent,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { addDays, utc, weeksOf } from "@bragnan/client/calendar";
import { FilePicture } from "../FilePicture";
import { FactList } from "./figures";
import { Frame, Line, Prose, Tag, toneInk } from "./parts";

/** A way to follow: what is done, where one is, what is left. */
export function Steps({ title, items }: StepsView) {
  const t = useTranslations("views");
  const states = items.some((i) => i.status);
  // The line is drawn as far as the last step reached.
  const reached = items.findLastIndex((i) => i.status === "done" || i.status === "now");
  return (
    <Frame title={title}>
      <Timeline active={states ? reached : -1} bulletSize={26} lineWidth={2} color="accent">
        {items.map((item, i) => (
          <Timeline.Item
            key={i}
            bullet={
              item.status === "done" ? (
                <IconCheck size={15} aria-hidden="true" />
              ) : (
                <span className="text-xs font-semibold tabular-nums">{i + 1}</span>
              )
            }
            title={
              <span className="text-sm font-medium">
                <Line>{item.title}</Line>
                {item.status === "now" && (
                  <span className="ms-2">
                    <Tag>{t("now")}</Tag>
                  </span>
                )}
                {item.status === "done" && <span className="sr-only"> ({t("done")})</span>}
              </span>
            }
          >
            {item.text && <Prose muted>{item.text}</Prose>}
          </Timeline.Item>
        ))}
      </Timeline>
    </Frame>
  );
}

/** What happens, in order. */
export function TimelineOf({ title, items }: TimelineView) {
  return (
    <Frame title={title}>
      <Timeline active={items.length} bulletSize={14} lineWidth={2} color="accent">
        {items.map((item, i) => (
          <Timeline.Item
            key={i}
            title={
              <span className="flex flex-wrap items-baseline gap-x-2 text-sm font-medium">
                {item.when && <span className="text-xs text-accent tabular-nums">{item.when}</span>}
                <span>
                  <Line>{item.title}</Line>
                </span>
              </span>
            }
          >
            {item.text && <Prose muted>{item.text}</Prose>}
          </Timeline.Item>
        ))}
      </Timeline>
    </Frame>
  );
}

export function TabsOf({ items }: TabsView) {
  return (
    <div className="view view-framed">
      {/* All stay in the page: a slider in one changes the figures of another. */}
      <Tabs defaultValue="0" keepMounted>
        <Tabs.List mb="sm">
          {items.map((item, i) => (
            <Tabs.Tab key={i} value={String(i)}>
              {item.title}
            </Tabs.Tab>
          ))}
        </Tabs.List>
        {items.map((item, i) => (
          <Tabs.Panel key={i} value={String(i)}>
            <Prose>{item.text}</Prose>
          </Tabs.Panel>
        ))}
      </Tabs>
    </div>
  );
}

export function AccordionOf({ items }: AccordionView) {
  const open = items.flatMap((item, i) => (item.open ? [String(i)] : []));
  return (
    <Accordion multiple defaultValue={open} variant="separated" radius="md" className="view view-accordion">
      {items.map((item, i) => (
        <Accordion.Item key={i} value={String(i)}>
          <Accordion.Control>
            <span className="text-sm font-medium">
              <Line>{item.title}</Line>
            </span>
          </Accordion.Control>
          <Accordion.Panel>
            <Prose>{item.text}</Prose>
          </Accordion.Panel>
        </Accordion.Item>
      ))}
    </Accordion>
  );
}

const CALLOUT: Record<Tone, typeof IconInfoCircle> = {
  info: IconInfoCircle,
  good: IconCircleCheck,
  warning: IconAlertTriangle,
  danger: IconUrgent,
  neutral: IconBulb,
};

/** One thing not to miss. */
export function Callout({ tone = "info", title, text }: CalloutView) {
  const t = useTranslations("views.tones");
  const Icon = CALLOUT[tone];
  return (
    <Alert
      role="note"
      className="view"
      radius="md"
      variant="light"
      color={toneInk[tone]}
      icon={<Icon size={18} aria-label={t(tone)} role="img" />}
      title={title && <Line>{title}</Line>}
      styles={{
        root: { background: `color-mix(in srgb, ${toneInk[tone]} 10%, transparent)` },
        title: { color: "var(--ink)" },
        message: { color: "var(--ink)" },
      }}
    >
      <Prose>{text}</Prose>
    </Alert>
  );
}

/** Options side by side. */
export function Cards({ title, items }: CardsView) {
  const t = useTranslations("views");
  return (
    <Frame title={title} bare>
      <ul className="view-cards">
        {items.map((item, i) => (
          <li key={i}>
            {item.picture && <FilePicture id={item.picture} alt="" />}
            <div className="flex items-start justify-between gap-2">
              <h5 className="m-0 min-w-0 text-sm font-semibold [overflow-wrap:anywhere]">
                <Line>{item.title}</Line>
              </h5>
              {item.badge && <Tag tone={item.tone}>{item.badge}</Tag>}
            </div>
            {item.text && <Prose muted>{item.text}</Prose>}
            {item.facts && <FactList items={item.facts} />}
            {item.link && (
              <a
                href={item.link}
                target="_blank"
                rel="noopener noreferrer nofollow"
                className="mt-auto inline-flex items-center gap-1 text-sm"
                aria-label={t("openTitle", { title: item.title })}
              >
                {siteOf(item.link)}
                <IconExternalLink size={14} aria-hidden="true" />
              </a>
            )}
          </li>
        ))}
      </ul>
    </Frame>
  );
}

/** For and against. */
export function ProsCons({ title, pros, cons }: ProsConsView) {
  const t = useTranslations("views");
  const side = (name: "pros" | "cons", lines: string[], Icon: typeof IconPlus, color: string) => (
    <div>
      <h5 className="m-0 mb-2 text-sm font-semibold" style={{ color }}>
        {t(name)}
      </h5>
      <ul className="m-0 flex list-none flex-col gap-2 p-0 text-sm">
        {lines.map((line, i) => (
          <li key={i} className="m-0 flex gap-2">
            <Icon size={16} color={color} className="mt-0.5 shrink-0" aria-hidden="true" />
            <span className="min-w-0">
              <Line>{line}</Line>
            </span>
          </li>
        ))}
        {lines.length === 0 && <li className="text-muted">{t("nothingThere")}</li>}
      </ul>
    </div>
  );
  return (
    <Frame title={title}>
      <div className="grid gap-5 sm:grid-cols-2">
        {side("pros", pros, IconPlus, "var(--ok)")}
        {side("cons", cons, IconMinus, "var(--danger)")}
      </div>
    </Frame>
  );
}

/** What is inside what; a branch opens and closes. */
export function TreeOf({ title, items }: TreeView) {
  return (
    <Frame title={title}>
      <Branches items={items} />
    </Frame>
  );
}

function Branches({ items }: { items: Branch[] }) {
  return (
    <ul className="view-tree">
      {items.map((item, i) => {
        const words = (
          <>
            <Line>{item.label}</Line>
            {item.note && <span className="ms-2 text-xs text-muted">{item.note}</span>}
          </>
        );
        return (
          <li key={i}>
            {item.items?.length ? (
              <details open>
                <summary>{words}</summary>
                <Branches items={item.items} />
              </details>
            ) : (
              <span className="view-leaf">{words}</span>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** A month and its events. */
export function CalendarOf({ title, month, events }: CalendarView) {
  const t = useTranslations("views");
  const format = useFormatter();
  const locale = useLocale();
  const first = events.map((e) => e.date).toSorted()[0]!;
  const of = month ?? first.slice(0, 7);
  const weeks = weeksOf(of, locale === "en" ? 0 : 1);
  const on = (day: string) => events.filter((e) => e.date <= day && day <= (e.until ?? e.date));
  const name = format.dateTime(utc(`${of}-01`), { month: "long", year: "numeric", timeZone: "UTC" });
  // What the month does not show is said under it.
  const elsewhere = events.filter(
    (e) => (e.until ?? e.date) < weeks[0]![0]! || e.date > addDays(weeks.at(-1)![0]!, 6),
  );
  return (
    <Frame title={title ? `${title} · ${name}` : name}>
      <div className="overflow-x-auto" tabIndex={0} role="group" aria-label={name}>
        <table className="view-calendar">
          <thead>
            <tr>
              {weeks[0]!.map((day) => (
                <th key={day} scope="col">
                  <abbr title={format.dateTime(utc(day), { weekday: "long", timeZone: "UTC" })}>
                    {format.dateTime(utc(day), { weekday: "short", timeZone: "UTC" })}
                  </abbr>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {weeks.map((week) => (
              <tr key={week[0]}>
                {week.map((day) => (
                  <td key={day} data-out={day.slice(0, 7) !== of || undefined}>
                    <span className="text-xs text-muted tabular-nums">{Number(day.slice(8))}</span>
                    {on(day).map((e, i) => (
                      <span key={i} className="view-event" style={{ borderColor: toneInk[e.tone ?? "info"] }}>
                        {e.time && <span className="text-muted tabular-nums">{e.time} </span>}
                        {e.title}
                      </span>
                    ))}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {elsewhere.length > 0 && (
        <p className="m-0 mt-3 text-xs text-muted">
          {t("otherDates")}{" "}
          {elsewhere
            .map(
              (e) => `${format.dateTime(utc(e.date), { dateStyle: "medium", timeZone: "UTC" })}: ${e.title}`,
            )
            .join(" · ")}
        </p>
      )}
    </Frame>
  );
}

/** Cards in columns. */
export function Board({ title, columns }: BoardView) {
  const t = useTranslations("views");
  return (
    <Frame title={title} bare>
      <div className="view-board" tabIndex={0} role="group" aria-label={title ?? t("board")}>
        {columns.map((column, c) => (
          <section key={c} aria-label={column.title}>
            <h5 className="m-0 flex items-center justify-between gap-2 text-sm font-semibold">
              {column.title}
              <span className="text-xs font-normal text-muted tabular-nums">{column.items.length}</span>
            </h5>
            <ul className="m-0 flex list-none flex-col gap-2 p-0">
              {column.items.map((item, i) => (
                <li key={i}>
                  <span className="text-sm font-medium">
                    <Line>{item.title}</Line>
                  </span>
                  {item.text && (
                    <span className="text-xs text-muted">
                      <Line>{item.text}</Line>
                    </span>
                  )}
                  {item.badge && (
                    <span>
                      <Tag tone={item.tone}>{item.badge}</Tag>
                    </span>
                  )}
                </li>
              ))}
              {column.items.length === 0 && <li className="text-xs text-muted">{t("nothingThere")}</li>}
            </ul>
          </section>
        ))}
      </div>
    </Frame>
  );
}

/** What changed between two texts, line by line. */
export function Diff({ title, before, after }: DiffView) {
  const t = useTranslations("views");
  const said = { same: "", added: `${t("added")}: `, removed: `${t("removed")}: ` };
  return (
    <Frame title={title ?? t("changes")} bare>
      <div className="view-diff" tabIndex={0} role="group" aria-label={title ?? t("changes")}>
        {diffLines(before, after).map((line, i) => (
          <div key={i} data-kind={line.kind}>
            <span aria-hidden="true">{{ same: " ", added: "+", removed: "−" }[line.kind]}</span>
            <span className="sr-only">{said[line.kind]}</span>
            <span>{line.text || " "}</span>
          </div>
        ))}
      </div>
    </Frame>
  );
}

/** Where what is said comes from. */
export function Sources({ items }: SourcesView) {
  const t = useTranslations("views");
  return (
    <Frame title={t("sources")}>
      <ol className="view-sources">
        {items.map((item, i) => (
          <li key={i}>
            <a href={item.url} target="_blank" rel="noopener noreferrer nofollow">
              {item.title}
            </a>
            <span className="text-xs text-muted">
              {siteOf(item.url)}
              {item.about && ` · ${item.about}`}
            </span>
          </li>
        ))}
      </ol>
    </Frame>
  );
}
