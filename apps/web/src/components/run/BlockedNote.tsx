"use client";

import { Button } from "@mantine/core";
import { blockWays, type Blocked, type BlockWays } from "@bragnan/client/blocks";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useCan } from "@/lib/access";
import { routeOf } from "@/lib/routes";
import { useUi } from "@/lib/store";

/** What is full, since when, and the ways out of it, each with its button (ADR-0142). */
export function BlockedNote({
  blocked,
  since,
  said = false,
  className = "",
}: {
  blocked: Blocked;
  /** Shown while it waits, second after second. */
  since?: string | null;
  /** What is full is already written above: only the ways out. */
  said?: boolean;
  className?: string;
}) {
  const t = useTranslations("blocks");
  const ways = blockWays(blocked, useCan("server"));
  if (!ways) return null;
  const text = said
    ? null
    : [
        t(`kinds.${ways.kind}`, { used: blocked.used ?? 0, limit: blocked.limit ?? 0 }),
        // Refused or failed, nothing goes on by itself any more.
        ways.wait && since && t("wait"),
      ]
        .filter(Boolean)
        .join(" ");
  return (
    <div
      className={`flex flex-col items-start gap-2 text-start text-xs text-muted ${className}`}
      data-testid="blocked-note"
    >
      {text && <p className="m-0">{text}</p>}
      {since && <Waited since={since} />}
      <Room ways={ways} />
      <BlockedButtons ways={ways} />
    </div>
  );
}

/** Whether this server can take more, or who decides it. */
function Room({ ways }: { ways: BlockWays }) {
  const t = useTranslations("blocks");
  if (ways.room === null && !ways.ask) return null;
  return (
    <p className="m-0">
      {ways.ask ? t("ask") : ways.room === 0 ? t("noRoom") : t("room", { count: ways.room ?? 0 })}
    </p>
  );
}

function BlockedButtons({ ways }: { ways: BlockWays }) {
  const t = useTranslations("blocks");
  const go = useUi((s) => s.go);
  if (ways.buttons.length === 0) return null;
  return (
    <div className="flex flex-wrap gap-2">
      {ways.buttons.map(({ way, path }) => (
        <Button
          key={way}
          size="compact-sm"
          radius="xl"
          variant="light"
          onClick={() => {
            const route = routeOf(path);
            if (route) go(route);
          }}
        >
          {way === "raise" ? t("raise") : t(`buttons.${ways.kind}`)}
        </Button>
      ))}
    </div>
  );
}

/** The time it has waited, second after second; not read aloud each time. */
function Waited({ since }: { since: string }) {
  const t = useTranslations("blocks");
  const format = useFormatter();
  const now = useNow({ updateInterval: 1000 });
  const seconds = Math.max(0, Math.round((now.getTime() - Date.parse(since)) / 1000));
  const [value, unit] =
    seconds < 60 ? [seconds, "second" as const] : [Math.floor(seconds / 60), "minute" as const];
  return (
    <p className="m-0 tabular-nums" aria-live="off">
      {t("waited", { time: format.number(value, { style: "unit", unit, unitDisplay: "short" }) })}
    </p>
  );
}
