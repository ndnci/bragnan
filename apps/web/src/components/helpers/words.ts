import { useFormatter, useTranslations } from "next-intl";
import type { RequestHelper } from "@/lib/api";
import { useToolTitle } from "@/lib/tools";
import { moodOf } from "./corona";

/** "Helper 3 · Compare prices", or its number alone for one that was given no goal. */
export function useHelperName() {
  const t = useTranslations("helpers");
  return (h: Pick<RequestHelper, "number" | "goal">) =>
    h.goal ? t("named", { number: h.number, goal: h.goal }) : t("nameless", { number: h.number });
}

/** A time spent, in the largest two units: 42 s, 3 min 5 s, 1 h 12 min. */
export function useSpent() {
  const format = useFormatter();
  const unit = (value: number, of: "second" | "minute" | "hour") =>
    format.number(value, { style: "unit", unit: of, unitDisplay: "short" });
  return (ms: number) => {
    const s = Math.max(0, Math.round(ms / 1000));
    if (s < 60) return unit(s, "second");
    const [m, h] = [Math.floor(s / 60), Math.floor(s / 3600)];
    if (h > 0) return m % 60 ? `${unit(h, "hour")} ${unit(m % 60, "minute")}` : unit(h, "hour");
    return s % 60 ? `${unit(m, "minute")} ${unit(s % 60, "second")}` : unit(m, "minute");
  };
}

/** What a helper does now, or how it ended, in one line. */
export function useHelperLine() {
  const t = useTranslations("helpers");
  const title = useToolTitle();
  const spent = useSpent();
  return (h: RequestHelper) => {
    const time = spent(h.elapsed_ms);
    switch (moodOf(h.status)) {
      case "works":
        if (h.cancel_requested) return t("line.stopping");
        return h.tool
          ? t("line.doing", { action: title(h.tool, h.tool), time })
          : t("line.thinking", { time });
      case "waits":
        return t(h.status === "paused" ? "line.paused" : "line.waiting");
      case "done":
        return t("line.done", { time });
      default:
        return h.status === "cancelled" ? t("line.stopped") : t("line.failed");
    }
  };
}
