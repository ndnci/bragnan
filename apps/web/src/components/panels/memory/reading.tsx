"use client";

import type { Schemas } from "@bragnan/sdk";
import { Alert, Button } from "@mantine/core";
import { IconAlertTriangle, IconPhotoSearch, IconRefresh } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useReadSourceAgain } from "@/lib/api";
import { useUi } from "@/lib/store";
import { InfoBadge } from "../../Explain";
import { useNotify } from "../ui";

type Source = Schemas["Source"];

/** Reasons the texts know; any other is said in the words of the server. */
const WHY = [
  "too_large",
  "empty",
  "unreadable",
  "no_model_sees",
  "budget",
  "model_failed",
  "internal",
] as const;
/** Those that another try cannot change. */
const FOR_GOOD: readonly string[] = ["too_large"];
const UNREAD = ["too_many", "no_model_sees", "budget"] as const;

const metadata = (s: Source) => s.metadata as Record<string, unknown>;
const count = (value: unknown) => (typeof value === "number" ? value : 0);

/** Why a document could not be read, and what can be done about it. */
export function NotRead({ source: s }: { source: Source }) {
  const t = useTranslations("memory.documents");
  const again = useReadSourceAgain();
  const notify = useNotify();
  const openSettings = useUi((s) => s.openSettings);
  if (s.status !== "failed") return null;
  const why = WHY.find((w) => w === metadata(s).why);
  return (
    <Alert color="red" icon={<IconAlertTriangle size={16} aria-hidden="true" />} p="xs" mt={6}>
      <p className="m-0 text-xs">{why ? t(`why.${why}`) : (s.error ?? t("statusesInfo.failed"))}</p>
      {s.owned && !FOR_GOOD.includes(why ?? "") && (
        <div className="mt-2 flex flex-wrap gap-2">
          {why === "no_model_sees" && (
            <Button size="compact-xs" variant="default" onClick={() => openSettings("models")}>
              {t("addModel")}
            </Button>
          )}
          <Button
            size="compact-xs"
            variant="default"
            leftSection={<IconRefresh size={13} aria-hidden="true" />}
            loading={again.isPending}
            onClick={() => again.mutate(s.id, { onError: notify.error })}
          >
            {t("again")}
          </Button>
        </div>
      )}
    </Alert>
  );
}

/** How many pages a model read from their picture, and how many were not read. */
export function PagesSeen({ source: s }: { source: Source }) {
  const t = useTranslations("memory.documents");
  const m = metadata(s);
  const seen = count(m.pages_seen);
  const unread = count(m.pages_unread);
  if (s.status !== "indexed" || (seen === 0 && unread === 0)) return null;
  const reason = UNREAD.find((w) => w === m.why_unread) ?? "other";
  return (
    <>
      {seen > 0 && (
        <InfoBadge
          info={t("seenInfo", { model: typeof m.read_by === "string" ? m.read_by : "Bragnan" })}
          size="xs"
          variant="outline"
          color="gray"
          leftSection={<IconPhotoSearch size={11} aria-hidden="true" />}
        >
          {t("seen", { count: seen })}
        </InfoBadge>
      )}
      {unread > 0 && (
        <InfoBadge info={t(`unreadInfo.${reason}`)} size="xs" variant="outline" color="yellow">
          {t("unread", { count: unread })}
        </InfoBadge>
      )}
    </>
  );
}
