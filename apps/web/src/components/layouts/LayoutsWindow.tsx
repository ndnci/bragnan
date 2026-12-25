"use client";

import { Button, Chip, SegmentedControl, Switch, TextInput, useComputedColorScheme } from "@mantine/core";
import { IconCheck, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { setLook, useLook } from "@/lib/layoutLook";
import {
  findLayouts,
  LAYOUTS,
  OF_THE_INSTANCE,
  PHONES,
  pictureOf,
  SAME,
  traitsOf,
  type Layout,
  type Trait,
} from "@/lib/layouts";
import { useHologram, usePhoneLayout, useSphere, useStepsOpen, useWideLayout } from "@/lib/preferences";
import { InfoBadge } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { Empty } from "../panels/ui";
import { Viewer } from "../pictures/Viewer";
import { LayoutPicture } from "./LayoutPicture";

/** The two screens there are arrangements for: which ones, and which of them follows something else. */
const SCREENS = {
  wide: { layouts: LAYOUTS, filters: traitsOf(LAYOUTS), follows: OF_THE_INSTANCE },
  phone: { layouts: PHONES, filters: traitsOf(PHONES), follows: SAME },
} as const;
export type Screen = keyof typeof SCREENS;

/** Every arrangement of the home screen: what it looks like, what it is for, and choosing it. */
export default function LayoutsWindow({
  opened,
  screen,
  onScreen,
  onClose,
}: {
  opened: boolean;
  screen: Screen;
  onScreen: (screen: Screen) => void;
  onClose: () => void;
}) {
  const t = useTranslations("settings.layout");
  const { look, choice } = useLook();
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
      <div className="flex flex-col gap-4" data-testid="layouts-window">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <SegmentedControl
            data-views
            aria-label={t("screens.label")}
            value={screen}
            onChange={(v) => onScreen(v === "phone" ? "phone" : "wide")}
            data={[
              { value: "wide", label: t("screens.wide") },
              { value: "phone", label: t("screens.phone") },
            ]}
          />
          {choice && (
            <SegmentedControl
              data-views
              aria-label={t("looks.label")}
              value={look}
              onChange={(v) => setLook(v === "drawings" ? "drawings" : "pictures")}
              data={[
                { value: "pictures", label: t("looks.pictures") },
                { value: "drawings", label: t("looks.drawings") },
              ]}
            />
          )}
        </div>
        <Choice key={screen} screen={screen} />
      </div>
    </LargeWindow>
  );
}

function Choice({ screen }: { screen: Screen }) {
  const t = useTranslations("settings.layout");
  const { layouts, filters, follows } = SCREENS[screen];
  const phone = screen === "phone";
  const of = { wide: useWideLayout(), phone: usePhoneLayout() };
  const { layout: shown, chosen, instance, choose } = of[screen];
  const at = phone ? "phone." : "";
  const [words, setWords] = useState("");
  const [traits, setTraits] = useState<string[]>([]);
  const found = findLayouts(
    layouts,
    words,
    traits as Trait[],
    ({ id }) => `${t(`${at}names.${id}`)} ${t(`${at}hints.${id}`)}`,
  );
  const theme = useComputedColorScheme("dark");
  const [large, setLarge] = useState<number | null>(null);
  // Over this window: Escape closes the picture alone.
  useHoldsEscape(large !== null, () => setLarge(null));
  const pictures = found.map(({ id }) => ({
    src: pictureOf(id, phone, theme),
    caption: t(`${at}names.${id}`),
  }));
  return (
    <>
      {phone && <p className="m-0 text-xs text-muted">{t("phone.about")}</p>}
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
        {filters.length > 0 && (
          <Chip.Group multiple value={traits} onChange={setTraits}>
            <div role="group" aria-label={t("filters")} className="flex flex-wrap gap-1.5">
              {filters.map((trait) => (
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
        <ul className="layout-cards" aria-label={t(`screens.${screen}`)} data-screen={screen}>
          {found.map((layout, i) => (
            <LayoutCard
              key={layout.id}
              layout={layout}
              phone={phone}
              name={t(`${at}names.${layout.id}`)}
              hint={t(`${at}hints.${layout.id}`)}
              current={layout.id === shown.id}
              ofInstance={!phone && layout.id === instance.id}
              onChoose={() => choose(layout.id)}
              onLarge={() => setLarge(i)}
            />
          ))}
        </ul>
      )}
      <Viewer pictures={pictures} at={large} onAt={setLarge} />
      <Options />
      {chosen !== follows && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2">
          <p className="m-0 min-w-0 flex-[1_1_260px] text-xs text-muted">
            {t(phone ? "phone.sameAs" : "instanceHas", { name: t(`${at}names.${instance.id}`) })}
          </p>
          <Button size="xs" variant="default" onClick={() => choose(follows)}>
            {t(phone ? "phone.follow" : "follow")}
          </Button>
        </div>
      )}
    </>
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
  phone,
  name,
  hint,
  current,
  ofInstance,
  onChoose,
  onLarge,
}: {
  layout: Layout;
  phone: boolean;
  name: string;
  hint: string;
  current: boolean;
  ofInstance: boolean;
  onChoose: () => void;
  onLarge: () => void;
}) {
  const t = useTranslations("settings.layout");
  return (
    <li
      className="layout-card"
      data-current={current ? "" : undefined}
      aria-current={current ? "true" : undefined}
      data-testid={`layout-${layout.id}`}
    >
      <div className="flex min-h-[22px] flex-wrap content-start items-center justify-between gap-2">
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
      <LayoutPicture layout={layout} phone={phone} name={name} onOpen={onLarge} />
      <p className="m-0 text-xs leading-relaxed text-muted">{hint}</p>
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
