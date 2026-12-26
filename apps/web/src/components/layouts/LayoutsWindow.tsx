"use client";

import { Button, Chip, SegmentedControl, Switch, TextInput, useComputedColorScheme } from "@mantine/core";
import { IconCheck, IconSearch, IconSparkles } from "@tabler/icons-react";
import { useMutation } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { unwrap } from "@bragnan/sdk";
import { useState } from "react";
import { api, useAgentReady } from "@/lib/api";
import { setLook, useLook } from "@/lib/layoutLook";
import {
  findLayouts,
  LAYOUTS,
  OF_THE_INSTANCE,
  PHONES,
  pictureOf,
  SAME,
  suggestedLayouts,
  traitsOf,
  type Layout,
  type Trait,
} from "@/lib/layouts";
import { useHologram, usePhoneLayout, useSphere, useStepsOpen, useWideLayout } from "@/lib/preferences";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { AskProgress } from "../AskProgress";
import { InfoBadge, SubmitButton } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { Empty, useNotify } from "../panels/ui";
import { Viewer } from "../pictures/Viewer";
import { LayoutPicture } from "./LayoutPicture";

/** The two screens there are arrangements for: which ones, and which of them follows something else. */
const SCREENS = {
  wide: { layouts: LAYOUTS, filters: traitsOf(LAYOUTS), follows: OF_THE_INSTANCE },
  phone: { layouts: PHONES, filters: traitsOf(PHONES), follows: SAME },
} as const;
export type Screen = keyof typeof SCREENS;

/** What is chosen now, and choosing another: of a person (`useWideLayout`), or of everyone here. */
export type Kept = Pick<ReturnType<typeof useWideLayout>, "layout" | "chosen" | "instance" | "choose">;

/**
 * Every arrangement of the home screen: what it looks like, what it is for, and choosing it. With
 * `everyone`, what those who choose nothing have (Administration): a wide screen, which phones follow.
 */
export default function LayoutsWindow({
  opened,
  screen,
  onScreen,
  onClose,
  everyone,
}: {
  opened: boolean;
  screen: Screen;
  onScreen?: (screen: Screen) => void;
  onClose: () => void;
  everyone?: Kept;
}) {
  const t = useTranslations("settings.layout");
  const to = useTranslations("options.units.home_layout");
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
          <span className="block text-xs leading-snug text-muted">{everyone ? to("about") : t("about")}</span>
        </span>
      }
    >
      <div className="flex flex-col gap-4" data-testid="layouts-window">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {onScreen && (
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
          )}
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
        {everyone ? (
          <Choice screen={screen} kept={everyone} everyone />
        ) : (
          <Mine key={screen} screen={screen} />
        )}
      </div>
    </LargeWindow>
  );
}

/** The choice of the person who is signed in. */
function Mine({ screen }: { screen: Screen }) {
  const of = { wide: useWideLayout(), phone: usePhoneLayout() };
  return <Choice screen={screen} kept={of[screen]} />;
}

function Choice({ screen, kept, everyone = false }: { screen: Screen; kept: Kept; everyone?: boolean }) {
  const t = useTranslations("settings.layout");
  const ta = useTranslations("allRequests");
  const { layouts, filters, follows } = SCREENS[screen];
  const phone = screen === "phone";
  const at = phone ? "phone." : "";
  const { chosen, instance, choose } = kept;
  const [words, setWords] = useState("");
  const [traits, setTraits] = useState<string[]>([]);
  const ask = useAsk(screen);
  return (
    <>
      {phone && <p className="m-0 text-xs text-muted">{t("phone.about")}</p>}
      <form
        className="flex flex-wrap items-center gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          ask.start(words);
        }}
      >
        <TextInput
          type="search"
          className="min-w-[220px] flex-1"
          maxLength={2000}
          aria-label={t("search")}
          placeholder={t("search")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={words}
          onChange={(e) => {
            setWords(e.currentTarget.value);
            ask.clear();
          }}
        />
        <SubmitButton
          size="sm"
          variant="light"
          leftSection={<IconSparkles size={15} aria-hidden="true" />}
          loading={ask.starting}
          disabled={!words.trim() || ask.missing}
          reason={ask.missing ? ta("findOff") : t("ask.about")}
        >
          {ta("ways.find")}
        </SubmitButton>
      </form>
      {ask.id ? (
        <Suggested
          key={ask.id}
          id={ask.id}
          screen={screen}
          kept={kept}
          everyone={everyone}
          onAll={ask.clear}
        />
      ) : (
        <>
          <p className="m-0 text-xs text-muted">{t("ask.about")}</p>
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
          <Cards
            screen={screen}
            kept={kept}
            everyone={everyone}
            found={findLayouts(
              layouts,
              words,
              traits as Trait[],
              ({ id }) => `${t(`${at}names.${id}`)} ${t(`${at}hints.${id}`)}`,
            )}
          />
        </>
      )}
      {!everyone && <Options />}
      {!everyone && chosen !== follows && (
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

/** Those found, and one of their pictures large. `why`: what the assistant says of each. */
function Cards({
  screen,
  kept,
  everyone,
  found,
  why,
}: {
  screen: Screen;
  kept: Kept;
  everyone: boolean;
  found: readonly Layout[];
  why?: ReadonlyMap<string, string>;
}) {
  const t = useTranslations("settings.layout");
  const phone = screen === "phone";
  const at = phone ? "phone." : "";
  const { layout: shown, instance, choose } = kept;
  const theme = useComputedColorScheme("dark");
  const [large, setLarge] = useState<number | null>(null);
  // Over this window: Escape closes the picture alone.
  useHoldsEscape(large !== null, () => setLarge(null));
  if (found.length === 0) return <Empty>{t("none")}</Empty>;
  const pictures = found.map(({ id }) => ({
    src: pictureOf(id, phone, theme),
    caption: t(`${at}names.${id}`),
  }));
  return (
    <>
      <ul className="layout-cards" aria-label={t(`screens.${screen}`)} data-screen={screen}>
        {found.map((layout, i) => (
          <LayoutCard
            key={layout.id}
            layout={layout}
            phone={phone}
            name={t(`${at}names.${layout.id}`)}
            hint={t(`${at}hints.${layout.id}`)}
            why={why?.get(layout.id)}
            current={layout.id === shown.id}
            everyone={everyone}
            ofInstance={!phone && !everyone && layout.id === instance.id}
            onChoose={() => choose(layout.id)}
            onLarge={() => setLarge(i)}
          />
        ))}
      </ul>
      <Viewer pictures={pictures} at={large} onAt={setLarge} />
    </>
  );
}

/** Asks the assistant which arrangements suit what was written (`POST /me/layouts/suggest`). */
function useAsk(screen: Screen) {
  const notify = useNotify();
  const agent = useAgentReady();
  const [id, setId] = useState<string | null>(null);
  const missing = !agent.loading && !agent.ready;
  const { mutate, isPending: starting } = useMutation({
    mutationFn: (question: string) =>
      unwrap(api.POST("/api/v1/me/layouts/suggest", { body: { question, screen } })),
    onSuccess: ({ run }) => setId(run.id),
    onError: notify.error,
  });
  const start = (words: string) => {
    if (words.trim() && !missing && !starting) mutate(words.trim());
  };
  return { id, missing, starting, start, clear: () => setId(null) };
}

/** What it answers, as it comes: those it suggests, each with its reason. */
function Suggested({
  id,
  screen,
  kept,
  everyone,
  onAll,
}: {
  id: string;
  screen: Screen;
  kept: Kept;
  everyone: boolean;
  onAll: () => void;
}) {
  const t = useTranslations("settings.layout");
  const run = useRunStream(id, { quiet: true });
  const { suggested, rest } = suggestedLayouts(run.text, SCREENS[screen].layouts);
  const over = isTerminal(run.phase);
  return (
    <section
      className="flex flex-col gap-3"
      aria-label={t("ask.suggested", { count: suggested.length })}
      aria-busy={!over}
      data-testid="layouts-suggested"
    >
      <AskProgress id={id} run={run} working={t("ask.working")} />
      {over && (
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p role="status" className="m-0 min-w-0 flex-[1_1_260px] text-sm">
            {suggested.length > 0
              ? t("ask.suggested", { count: suggested.length })
              : run.phase === "succeeded" && (rest || t("none"))}
          </p>
          <Button size="xs" variant="default" onClick={onAll}>
            {t("ask.all")}
          </Button>
        </div>
      )}
      {suggested.length > 0 && (
        <Cards
          screen={screen}
          kept={kept}
          everyone={everyone}
          found={suggested.map((s) => s.layout)}
          why={new Map(suggested.map((s) => [s.layout.id, s.why]))}
        />
      )}
    </section>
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
  why,
  current,
  everyone,
  ofInstance,
  onChoose,
  onLarge,
}: {
  layout: Layout;
  phone: boolean;
  name: string;
  hint: string;
  /** Why the assistant suggests it. */
  why?: string;
  current: boolean;
  everyone: boolean;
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
            info={everyone ? t("instanceHas", { name }) : t("currentInfo")}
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
      {/* One line of the grid for both, so that the buttons side by side stay on the same line. */}
      <div className="flex flex-col gap-2">
        {why && why !== hint && (
          <p className="layout-why m-0 text-[13px] leading-relaxed">
            <IconSparkles size={14} aria-hidden="true" />
            <span>{why}</span>
          </p>
        )}
        <p className="m-0 text-xs leading-relaxed text-muted">{hint}</p>
      </div>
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
