import type { Automation } from "@/lib/api";
import { fromCron, fromRrule, WEEKDAYS } from "@/lib/schedule";

type T = (key: string, values?: Record<string, string | number>) => string;

/** One line saying when an automation runs, in the user's words where the schedule allows. */
export function describeTrigger(
  a: Pick<Automation, "trigger" | "schedule" | "schedule_kind" | "event_kind" | "event_filter" | "follows">,
  t: T,
) {
  switch (a.trigger) {
    case "schedule": {
      const minutes = a.schedule_kind === "cron" ? /^\*\/(\d+) \* \* \* \*$/.exec(a.schedule ?? "") : null;
      if (minutes) return t("when.minutes", { count: Number(minutes[1]) });
      const read = a.schedule_kind === "rrule" ? fromRrule : fromCron;
      const s = a.schedule ? read(a.schedule) : null;
      if (!s) return t("when.custom", { rule: a.schedule ?? "" });
      if (s.freq === "hourly") return t("when.hourly", { interval: s.interval, minute: s.minute });
      if (s.freq === "daily") return t("when.daily", { interval: s.interval, time: s.time });
      if (s.freq === "weekly") {
        const days = WEEKDAYS.filter((d) => s.days.includes(d))
          .map((d) => t(`weekdays.${d}`))
          .join(", ");
        return t("when.weekly", { interval: s.interval, time: s.time, days });
      }
      return t("when.monthly", { interval: s.interval, time: s.time, day: s.day });
    }
    case "once":
      return t("when.once");
    case "event":
      if (a.event_kind === "mcp.event") {
        const event = String((a.event_filter as Record<string, unknown>).event ?? "");
        return a.follows
          ? t("when.service", { event, service: a.follows.service })
          : t("when.serviceGone", { event });
      }
      if (a.event_kind === "words.said") {
        const words = (a.event_filter as { words?: string[] }).words ?? [];
        return t("when.words", { words: words.join(", ") });
      }
      return t(`events.${(a.event_kind ?? "").replace(".", "_")}`);
    case "webhook":
      return t("when.webhook");
    default:
      return t("when.manual");
  }
}

/** The rhythm of an automation of another assistant, in words; as it was written when there are none for it. */
export function describeRhythm(rhythm: string, t: T) {
  const rule = rhythm.trim().replace(/^RRULE:/i, "");
  const schedule_kind = /^FREQ=/i.test(rule) ? "rrule" : "cron";
  const known =
    schedule_kind === "rrule" ? fromRrule(rule) : /^\*\/\d+ \* \* \* \*$/.test(rule) || fromCron(rule);
  return known
    ? describeTrigger(
        {
          trigger: "schedule",
          schedule: rule,
          schedule_kind,
          event_kind: null,
          event_filter: {},
          follows: null,
        },
        t,
      )
    : rhythm;
}
