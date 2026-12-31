"use client";

import { Button } from "@mantine/core";
import {
  IconBolt,
  IconDatabase,
  IconLayoutDashboard,
  IconMessageQuestion,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { pressed, type Act, type TileButton } from "@bragnan/client/pages";
import { useAutomations, useRunAutomation } from "@/lib/api";
import { usePages } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { DisabledReason } from "../Explain";
import { useNotify } from "../panels/ui";
import { usePageData, useWriteValue } from "./data";

export const ACT_ICONS: Record<Act, Icon> = {
  page: IconLayoutDashboard,
  value: IconDatabase,
  ask: IconMessageQuestion,
  automation: IconBolt,
};

interface Press {
  /** What it does, said before it is pressed. */
  info?: string;
  /** Why it cannot be pressed. */
  reason?: string;
  run?: () => void;
}

/** Buttons a person made: each says what it does before it is pressed (ADR-0288). */
export function ButtonsTile({ buttons }: { buttons: readonly TileButton[] }) {
  const t = useTranslations("pages.buttons");
  const go = useUi((s) => s.go);
  const draftRequest = useUi((s) => s.draftRequest);
  const wants = (act: Act) => buttons.some((b) => b.act === act);
  const pages = usePages(wants("page"));
  const automations = useAutomations(wants("automation"));
  const run = useRunAutomation();
  const { values, change } = usePageData();
  const write = useWriteValue();
  const notify = useNotify();

  const pressOf = (b: TileButton): Press => {
    switch (b.act) {
      case "page": {
        const page = pages.data?.find((p) => p.id === b.page_id);
        if (!page) return pages.data ? { reason: t("gone.page") } : {};
        return {
          info: t("does.page", { name: page.name }),
          run: () => go({ panel: null, pages: page.id }),
        };
      }
      case "automation": {
        const one = automations.data?.find((a) => a.id === b.automation_id);
        if (!one) return automations.data ? { reason: t("gone.automation") } : {};
        return {
          info: t("does.automation", { name: one.name }),
          run: () =>
            run.mutate(one.id, {
              onSuccess: () => notify.saved(t("ran", { name: one.name })),
              onError: notify.error,
            }),
        };
      }
      case "ask":
        return { info: `${t("does.ask")} “${b.text ?? ""}”`, run: () => draftRequest(b.text ?? "") };
      case "value": {
        const v = values.find((x) => x.name === b.value);
        const { id } = v ?? {};
        if (!v || !id || !change || v.source || v.access === "see") return { reason: t("gone.value") };
        const name = v.label ?? v.name;
        const written = (value: unknown) => write({ ...v, value }) ?? t("nothing");
        const info =
          b.add !== undefined
            ? t("does.plus", {
                name,
                amount: `${b.add > 0 ? "+" : ""}${written(b.add)}`,
                worth: written(v.value),
              })
            : b.set !== undefined
              ? t("does.put", { name, worth: written(b.set) })
              : t("does.turn", { name });
        return {
          info,
          run: () => {
            const worth = pressed(b, v);
            if (worth !== undefined) change(id, worth);
          },
        };
      }
    }
  };

  return (
    <ul className="m-0 flex list-none flex-wrap gap-2 p-0 pt-1">
      {buttons.map((b, i) => {
        const press = pressOf(b);
        const Mark = ACT_ICONS[b.act];
        return (
          <li key={i} className="max-w-full">
            <DisabledReason reason={press.reason} info={press.info} className="inline-flex max-w-full">
              <Button
                variant="light"
                disabled={!press.run}
                loading={b.act === "automation" && run.isPending && run.variables === b.automation_id}
                leftSection={<Mark size={16} aria-hidden="true" />}
                onClick={press.run}
              >
                <span className="truncate" dir="auto">
                  {b.name}
                </span>
              </Button>
            </DisabledReason>
          </li>
        );
      })}
    </ul>
  );
}
