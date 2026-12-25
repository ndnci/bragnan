"use client";

import { Button, Chip, Switch, TextInput } from "@mantine/core";
import { IconCheck, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { findLayouts, LAYOUTS, OF_THE_INSTANCE, traitsOf, type Layout, type Trait } from "@/lib/layouts";
import { useHologram, useShownLayout, useSphere, useStepsOpen } from "@/lib/preferences";
import { InfoBadge } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { Empty } from "../panels/ui";
import { LayoutSketch } from "./LayoutSketch";

const FILTERS = traitsOf(LAYOUTS);

/** Every arrangement of the home screen: what it looks like, what it is for, and choosing it. */
export default function LayoutsWindow({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("settings.layout");
  useHoldsEscape(opened, onClose);
  return (
    <LargeWindow
      opened={opened}
      onClose={onClose}
      closeOnEscape={false}
      title={
        <span className="flex flex-col gap-1.5">
          <span className="text-[19px] font-semibold leading-tight tracking-[-0.4px]">{t("label")}</span>
          <span className="block text-xs leading-snug text-muted">{t("about")}</span>
        </span>
      }
    >
      <Choice />
    </LargeWindow>
  );
}

function Choice() {
  const t = useTranslations("settings.layout");
  const { layout: shown, chosen, instance, choose } = useShownLayout();
  const [words, setWords] = useState("");
  const [traits, setTraits] = useState<string[]>([]);
  const found = findLayouts(
    LAYOUTS,
    words,
    traits as Trait[],
    ({ id }) => `${t(`names.${id}`)} ${t(`hints.${id}`)}`,
  );
  return (
    <div className="flex flex-col gap-4" data-testid="layouts-window">
      <div className="flex flex-wrap items-center gap-3">
        <TextInput
          type="search"
          className="min-w-[220px] flex-1"
          aria-label={t("search")}
          placeholder={t("search")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={words}
          onChange={(e) => setWords(e.currentTarget.value)}
        />
        {FILTERS.length > 0 && (
          <Chip.Group multiple value={traits} onChange={setTraits}>
            <div role="group" aria-label={t("filters")} className="flex flex-wrap gap-1.5">
              {FILTERS.map((trait) => (
                <Chip key={trait} value={trait} size="xs" variant="light" color="accent">
                  {t(`traits.${trait}`)}
                </Chip>
              ))}
            </div>
          </Chip.Group>
        )}
      </div>
      {found.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="layout-cards" aria-label={t("label")}>
          {found.map((layout) => (
            <LayoutCard
              key={layout.id}
              layout={layout}
              current={layout.id === shown.id}
              ofInstance={layout.id === instance.id}
              onChoose={() => choose(layout.id)}
            />
          ))}
        </ul>
      )}
      <Options />
      {chosen !== OF_THE_INSTANCE && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2">
          <p className="m-0 min-w-0 flex-[1_1_260px] text-xs text-muted">
            {t("instanceHas", { name: t(`names.${instance.id}`) })}
          </p>
          <Button size="xs" variant="default" onClick={() => choose(OF_THE_INSTANCE)}>
            {t("follow")}
          </Button>
        </div>
      )}
    </div>
  );
}

/** What every arrangement has or not, as the person likes. */
function Options() {
  const t = useTranslations("settings.layout");
  const steps = useTranslations("settings.stepsOpen");
  const [sphere, setSphere] = useSphere();
  const [preview, setPreview] = useHologram();
  const [open, setOpen] = useStepsOpen();
  return (
    <fieldset className="m-0 flex flex-col gap-3 rounded-2xl border border-line bg-surface p-4">
      <legend className="px-1.5 text-[13px] font-semibold">{t("options")}</legend>
      <Switch
        label={t("sphere.label")}
        description={t("sphere.help")}
        checked={sphere}
        onChange={(e) => setSphere(e.currentTarget.checked)}
      />
      <Switch
        label={t("preview.label")}
        description={t("preview.help")}
        checked={preview}
        onChange={(e) => setPreview(e.currentTarget.checked)}
      />
      <Switch
        label={steps("label")}
        description={steps("help")}
        checked={open}
        onChange={(e) => setOpen(e.currentTarget.checked)}
      />
    </fieldset>
  );
}

function LayoutCard({
  layout,
  current,
  ofInstance,
  onChoose,
}: {
  layout: Layout;
  current: boolean;
  ofInstance: boolean;
  onChoose: () => void;
}) {
  const t = useTranslations("settings.layout");
  const name = t(`names.${layout.id}`);
  return (
    <li
      className="layout-card"
      data-current={current ? "" : undefined}
      aria-current={current ? "true" : undefined}
      data-testid={`layout-${layout.id}`}
    >
      <div className="flex min-h-[22px] flex-wrap items-center justify-between gap-2">
        <h3 className="m-0 text-sm font-semibold">{name}</h3>
        {current ? (
          <InfoBadge
            info={t("currentInfo")}
            size="sm"
            variant="light"
            leftSection={<IconCheck size={11} aria-hidden="true" />}
          >
            {t("current")}
          </InfoBadge>
        ) : (
          ofInstance && (
            <InfoBadge info={t("instanceHas", { name })} size="sm" variant="light" color="gray">
              {t("ofInstance")}
            </InfoBadge>
          )
        )}
      </div>
      <LayoutSketch layout={layout} />
      <p className="m-0 flex-1 text-xs leading-relaxed text-muted">{t(`hints.${layout.id}`)}</p>
      <Button
        size="xs"
        variant={current ? "default" : "filled"}
        disabled={current}
        // Its badge says so.
        data-reason-shown
        onClick={onChoose}
        aria-label={`${t("choose")}: ${name}`}
      >
        {t("choose")}
      </Button>
    </li>
  );
}
