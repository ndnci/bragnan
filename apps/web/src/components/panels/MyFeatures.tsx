"use client";

import { Button, SegmentedControl, Textarea, TextInput } from "@mantine/core";
import { IconEye, IconEyeOff, IconSearch, IconSend } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { Alert } from "@/components/Alert";
import { useCan } from "@/lib/access";
import { type OfferedFeature, useAskForFeature, useOfferedFeatures } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { FEATURE_GROUPS, type FeatureFilter, shownFeatures, useFeatureWords } from "@/lib/features";
import { useHiddenFeatures } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { Explained, InfoBadge } from "../Explain";
import { FeatureIcon } from "../FeatureIcon";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

/** The server keeps no more (`feature_requests::MAX_NOTE`). */
const MOST = 500;

/**
 * My Bragnan → Features (ADR-0238): everything Bragnan can do here. What is on can be taken out of one's own menus;
 * what is off is asked for, and what is on can be asked to go, with a reason. Those who may turn it on go to the switches.
 */
export function MyFeatures() {
  const t = useTranslations("offered");
  const all = useTranslations();
  const features = useOfferedFeatures();
  const words = useFeatureWords();
  const admin = useCan("features");
  const openSettings = useUi((s) => s.openSettings);
  const [hidden] = useHiddenFeatures();
  const [typed, setTyped] = useState("");
  const [filter, setFilter] = useState<FeatureFilter>("all");
  if (features.isPending) return <PanelSkeleton />;
  if (features.isError) return <Alert color="red">{errorMessage(features.error, all)}</Alert>;
  const shown = shownFeatures(features.data, words, typed, filter);
  return (
    <div className="flex flex-col gap-4">
      <Card
        id="offered"
        title={t("title")}
        intro={t(admin ? "introAdmin" : "intro")}
        actions={
          admin && (
            <Explained info={t("switchesInfo")}>
              <Button size="xs" variant="default" onClick={() => openSettings("features")}>
                {t("switches")}
              </Button>
            </Explained>
          )
        }
      >
        <div className="flex flex-wrap items-center gap-3">
          <TextInput
            className="min-w-0 flex-[1_1_220px]"
            type="search"
            aria-label={all("features.search")}
            placeholder={all("features.search")}
            leftSection={<IconSearch size={16} aria-hidden="true" />}
            value={typed}
            onChange={(e) => setTyped(e.currentTarget.value)}
          />
          <SegmentedControl
            aria-label={all("features.filter")}
            value={filter}
            onChange={(v) => setFilter(v as FeatureFilter)}
            data={(["all", "on", "off"] as const).map((value) => ({
              value,
              label: all(`features.${value}`),
            }))}
          />
        </div>
      </Card>
      {shown.length === 0 && <Empty>{all("features.none")}</Empty>}
      {FEATURE_GROUPS.map((group) => {
        const here = shown.filter((f) => f.group === group);
        if (here.length === 0) return null;
        return (
          <section key={group} className="flex flex-col gap-2" aria-labelledby={`offered-${group}`}>
            <h3 id={`offered-${group}`} className="m-0 px-1 text-xs font-semibold text-muted">
              {all(`features.groups.${group}`)}
            </h3>
            <ul
              className="m-0 grid list-none grid-cols-1 gap-3 p-0 lg:grid-cols-2"
              aria-labelledby={`offered-${group}`}
            >
              {here.map((f) => (
                <Feature
                  key={f.id}
                  feature={f}
                  admin={admin}
                  hidden={hidden.includes(f.id)}
                  {...words(f.id)}
                />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function Feature({
  feature: f,
  admin,
  hidden,
  name,
  about,
}: {
  feature: OfferedFeature;
  admin: boolean;
  hidden: boolean;
  name: string;
  about: string;
}) {
  const t = useTranslations("offered");
  const ago = useRelativeTime();
  const id = useId();
  const [asking, setAsking] = useState(false);
  const openSettings = useUi((s) => s.openSettings);
  return (
    <li
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4"
      data-offered={f.id}
      aria-labelledby={`${id}-name`}
    >
      <div className="flex items-start gap-3">
        <FeatureIcon of={f.id} size={24} stroke={1.6} className="mt-0.5 shrink-0 text-accent" />
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <h4 id={`${id}-name`} className="m-0 min-w-0 flex-[1_1_140px] text-sm font-semibold">
              {name}
            </h4>
            {f.asked_at ? (
              <InfoBadge
                info={t(f.on ? "askedOffInfo" : "askedInfo", { when: ago(f.asked_at) })}
                size="sm"
                variant="light"
                color="accent"
              >
                {t(f.on ? "askedOff" : "asked")}
              </InfoBadge>
            ) : f.on && hidden ? (
              <InfoBadge info={t("hiddenInfo")} size="sm" variant="light" color="gray">
                {t("hidden")}
              </InfoBadge>
            ) : (
              <InfoBadge
                info={t(f.on ? "onInfo" : "offInfo")}
                size="sm"
                variant="light"
                color={f.on ? "green" : "gray"}
              >
                {t(f.on ? "on" : "off")}
              </InfoBadge>
            )}
          </div>
          <p className="m-0 text-xs text-muted">{about}</p>
        </div>
      </div>
      {asking ? (
        <Ask id={f.id} on={f.on} name={name} onClose={() => setAsking(false)} />
      ) : (
        <div className="mt-auto flex flex-wrap gap-2 empty:hidden">
          {f.on && f.menus && <Hide id={f.id} name={name} hidden={hidden} />}
          {admin && !f.on && (
            <Explained info={t("turnOnInfo")}>
              <Button
                size="xs"
                variant="default"
                aria-label={`${t("turnOn")}: ${name}`}
                data-info={t("turnOnInfo")}
                onClick={() => openSettings("features")}
              >
                {t("turnOn")}
              </Button>
            </Explained>
          )}
          {!admin && !f.asked_at && f.askable && (
            <Explained info={t(f.on ? "askOffInfo" : "askInfo")}>
              <Button
                size="xs"
                variant={f.on ? "subtle" : "light"}
                color={f.on ? "gray" : undefined}
                aria-label={`${t(f.on ? "askOff" : "ask")}: ${name}`}
                data-info={t(f.on ? "askOffInfo" : "askInfo")}
                onClick={() => setAsking(true)}
              >
                {t(f.on ? "askOff" : "ask")}
              </Button>
            </Explained>
          )}
        </div>
      )}
    </li>
  );
}

function Hide({ id, name, hidden }: { id: string; name: string; hidden: boolean }) {
  const t = useTranslations("offered");
  const [all, save] = useHiddenFeatures();
  const word = t(hidden ? "show" : "hide");
  return (
    <Explained info={t(hidden ? "showInfo" : "hideInfo")}>
      <Button
        size="xs"
        variant="default"
        leftSection={
          hidden ? <IconEye size={14} aria-hidden="true" /> : <IconEyeOff size={14} aria-hidden="true" />
        }
        aria-label={`${word}: ${name}`}
        data-info={t(hidden ? "showInfo" : "hideInfo")}
        onClick={() => save(hidden ? all.filter((x) => x !== id) : [...all, id])}
      >
        {word}
      </Button>
    </Explained>
  );
}

/** The reason goes with the request: the administrators decide with it. */
function Ask({ id, on, name, onClose }: { id: string; on: boolean; name: string; onClose: () => void }) {
  const t = useTranslations("offered");
  const all = useTranslations("common");
  const notify = useNotify();
  const ask = useAskForFeature();
  const [note, setNote] = useState("");
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        ask.mutate(
          { id, note: note.trim() },
          {
            onSuccess: () => (notify.saved(t(on ? "sentOff" : "sent", { name })), onClose()),
            onError: notify.error,
          },
        );
      }}
    >
      <Textarea
        data-autofocus
        autoFocus
        label={t(on ? "whyOff" : "why")}
        description={t("whyHelp")}
        maxLength={MOST}
        autosize
        minRows={2}
        value={note}
        onChange={(e) => setNote(e.currentTarget.value)}
      />
      <div className="flex flex-wrap gap-2">
        <Explained info={t("sendInfo")}>
          <Button
            type="submit"
            size="xs"
            loading={ask.isPending}
            leftSection={<IconSend size={14} aria-hidden="true" />}
          >
            {t("send")}
          </Button>
        </Explained>
        <Button size="xs" variant="subtle" color="gray" onClick={onClose}>
          {all("cancel")}
        </Button>
      </div>
    </form>
  );
}
