"use client";

import { Alert, Button, Checkbox, SegmentedControl, Switch } from "@mantine/core";
import { IconAlertTriangle, IconArrowRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { opens } from "@/lib/access";
import { useAutonomy, useMe, useSetAutonomy, useSetAutonomyMode } from "@/lib/api";
import {
  ALWAYS_ASKS,
  type AlwaysAsks,
  type Autonomy,
  type AutonomyMode,
  type AutonomySettings as Settings,
  type ModeChange,
  modeChanges,
  modeOpens,
} from "@/lib/autonomy";
import { confirmAction } from "@/lib/confirm";
import { useUi } from "@/lib/store";
import { GuideLink, InfoBadge } from "../Explain";
import { ModePicker } from "../ModePicker";
import { Card, PanelSkeleton, useNotify } from "./ui";

/** Administration → Autonomy: how much the assistant does without asking (ADR-0097). */
export function AutonomySettings() {
  const autonomy = useAutonomy();
  if (!autonomy.data) return <PanelSkeleton />;
  return (
    <div className="grid gap-3">
      <Mode now={autonomy.data} />
      <Who now={autonomy.data} />
      <AlwaysAsksList now={autonomy.data} />
      <Learning now={autonomy.data} />
    </div>
  );
}

/** The mode in place, and what another one would change before it is applied. */
function Mode({ now }: { now: Autonomy }) {
  const t = useTranslations("autonomy");
  const ts = useTranslations("settings.sandbox");
  const notify = useNotify();
  const apply = useSetAutonomyMode();
  const [picked, setPicked] = useState<AutonomyMode | null>(null);
  const [open, setOpen] = useState(true);
  const mode = picked ?? now.mode ?? null;
  const changes = mode ? modeChanges(now, mode) : [];
  const closed = mode ? modeOpens(now, mode) : [];
  const changed = changes.length > 0 || closed.length > 0;
  return (
    <Card
      id="autonomy-title"
      title={t("title")}
      intro={t("intro")}
      actions={
        <InfoBadge
          info={now.mode ? t(`modes.${now.mode}.about`) : t("customInfo")}
          variant="light"
          color={now.mode === "careful" ? "accent" : "yellow"}
        >
          {t("now", { mode: now.mode ? t(`modes.${now.mode}.name`) : t("custom") })}
        </InfoBadge>
      }
    >
      <ModePicker
        value={mode}
        onChange={setPicked}
        opensFeatures={closed.length > 0}
        busy={apply.isPending}
      />
      {/* A chosen mode says all it changes. The one in place comes back only when a setting
          was changed since: what was left closed then is not offered again and again. */}
      {mode && (picked ? changed : changes.length > 0) && (
        <section
          className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3"
          aria-labelledby="autonomy-changes"
        >
          <h4 id="autonomy-changes" className="m-0 text-sm font-semibold">
            {t("changes.title", { mode: t(`modes.${mode}.name`) })}
          </h4>
          {changes.length > 0 && (
            <ul className="m-0 flex list-none flex-col gap-1 p-0 text-xs">
              {changes.map((c) => (
                <li key={c.what === "ask" ? c.id : c.what} className="flex flex-wrap items-center gap-1">
                  <ChangeLine change={c} />
                </li>
              ))}
            </ul>
          )}
          {closed.length > 0 && (
            <Checkbox
              checked={open}
              onChange={(e) => setOpen(e.currentTarget.checked)}
              label={t("changes.open")}
              description={closed.map((f) => ts(`${f}.label`)).join(" · ")}
            />
          )}
          <Button
            className="self-start"
            size="compact-md"
            loading={apply.isPending}
            onClick={() =>
              apply.mutate(
                { mode, open_features: open && closed.length > 0 },
                {
                  onError: notify.error,
                  onSuccess: () => {
                    setPicked(null);
                    notify.saved(t("applied", { mode: t(`modes.${mode}.name`) }));
                  },
                },
              )
            }
          >
            {t("apply")}
          </Button>
        </section>
      )}
      <p className="m-0 text-xs text-muted">{t("never")}</p>
      <GuideLink page="docs/guide/autonomy" />
    </Card>
  );
}

/** A change a mode would make, in words. */
function ChangeLine({ change: c }: { change: ModeChange }) {
  const t = useTranslations("autonomy");
  const tl = useTranslations("options.units.learning");
  if (c.what === "ask") return t("changes.asksAgain", { what: t(`asks.${c.id}.label`) });
  const value = (v: string) => (c.what === "learning" ? tl(`value_${v}`) : t(`levels.${v}`));
  return (
    <>
      <b className="font-medium">{c.what === "learning" ? tl("name") : t(`who.${c.what}`)}:</b>
      <span className="text-muted">{value(c.from)}</span>
      <IconArrowRight size={12} className="rtl:rotate-180" role="img" aria-label={t("changes.becomes")} />
      <span>{value(c.to)}</span>
    </>
  );
}

/** Saves one setting, the others as they are. */
function useSave(now: Autonomy) {
  const notify = useNotify();
  const save = useSetAutonomy();
  return {
    isPending: save.isPending,
    set: (change: Partial<Settings>) =>
      save.mutate({ ...now.settings, ...change }, { onError: notify.error, onSuccess: () => notify.saved() }),
  };
}

/** Who the assistant is free for. */
function Who({ now }: { now: Autonomy }) {
  const t = useTranslations("autonomy");
  const tt = useTranslations("settings.tabs");
  const { isPending, set } = useSave(now);
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  return (
    <Card
      id="autonomy-who"
      title={t("who.title")}
      intro={t("who.intro")}
      actions={
        opens(role, "roles") && (
          <Button size="compact-sm" variant="default" onClick={() => openSettings("roles")}>
            {tt("roles")}
          </Button>
        )
      }
    >
      {(["admins", "others"] as const).map((who) => (
        <div key={who} className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0 flex-[1_1_240px]">
            <p id={`autonomy-${who}`} className="m-0 text-sm font-medium">
              {t(`who.${who}`)}
            </p>
            <p className="m-0 text-xs text-muted">{t(`who.${who}Help`)}</p>
          </div>
          <SegmentedControl
            size="xs"
            aria-labelledby={`autonomy-${who}`}
            value={now.settings[who]}
            disabled={isPending}
            onChange={(v) => set({ [who]: v as Settings["admins"] })}
            data={(["careful", "free"] as const).map((l) => ({ value: l, label: t(`levels.${l}`) }))}
          />
        </div>
      ))}
    </Card>
  );
}

/** What asks even where the assistant is free; taking something off says what it risks first. */
function AlwaysAsksList({ now }: { now: Autonomy }) {
  const t = useTranslations("autonomy");
  const { isPending, set } = useSave(now);
  const change = async (id: AlwaysAsks, on: boolean) => {
    if (!on && !(await confirmAction({ message: t(`asks.${id}.risk`), confirmLabel: t("asks.stop") }))) {
      return;
    }
    set({ [`ask_${id}`]: on });
  };
  return (
    <Card id="autonomy-asks" title={t("asks.title")} intro={t("asks.intro")}>
      {ALWAYS_ASKS.map((id) => (
        <div key={id} className="flex flex-col gap-2">
          <Switch
            label={t(`asks.${id}.label`)}
            description={t(`asks.${id}.help`)}
            checked={now.settings[`ask_${id}`]}
            disabled={isPending}
            onChange={(e) => void change(id, e.currentTarget.checked)}
          />
          {!now.settings[`ask_${id}`] && (
            <Alert
              color="yellow"
              variant="light"
              p="xs"
              className="ms-12"
              icon={<IconAlertTriangle size={16} aria-hidden="true" />}
            >
              <span className="text-xs">{t(`asks.${id}.risk`)}</span>
            </Alert>
          )}
        </div>
      ))}
    </Card>
  );
}

/** What becomes of what the assistant learns: a mode sets it, its own screen keeps it. */
function Learning({ now }: { now: Autonomy }) {
  const t = useTranslations("options.units.learning");
  const tt = useTranslations("settings.tabs");
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  return (
    <Card
      id="autonomy-learning"
      title={t("name")}
      intro={t("about")}
      actions={
        opens(role, "providers") && (
          <Button size="compact-sm" variant="default" onClick={() => openSettings("providers")}>
            {tt("providers")}
          </Button>
        )
      }
    >
      <p className="m-0 text-sm">{t(`value_${now.learning}`)}</p>
    </Card>
  );
}
