"use client";

import {
  ActionIcon,
  Button,
  Chip,
  Menu,
  SegmentedControl,
  Switch,
  TextInput,
  Tooltip,
  useComputedColorScheme,
} from "@mantine/core";
import {
  IconAdjustments,
  IconCheck,
  IconCopy,
  IconDots,
  IconPencil,
  IconPlus,
  IconSearch,
  IconSparkles,
  IconTrash,
} from "@tabler/icons-react";
import { useMutation } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { unwrap } from "@bragnan/sdk";
import { useState } from "react";
import { fieldErrors } from "@/lib/errors";
import { api, useAgentReady } from "@/lib/api";
import { setLook, useLook } from "@/lib/layoutLook";
import {
  findLayouts,
  instanceChoice,
  layoutFrom,
  LAYOUTS,
  madeOf,
  madeText,
  OF_THE_INSTANCE,
  onPhone,
  ownChoice,
  PHONES,
  pictureOf,
  SAME,
  settingsOf,
  suggestedLayouts,
  traitsOf,
  type Layout,
  type OwnLayout,
  type Trait,
} from "@/lib/layouts";
import {
  useHologram,
  useOwnLayouts,
  usePhoneLayout,
  useSphere,
  useStepsOpen,
  useWideLayout,
} from "@/lib/preferences";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { useSure } from "@/lib/useSure";
import { AskProgress } from "../AskProgress";
import { InfoBadge, SubmitButton } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { Empty, useNotify } from "../panels/ui";
import { Viewer } from "../pictures/Viewer";
import { LayoutEditor, type Draft } from "./LayoutEditor";
import { LayoutPicture } from "./LayoutPicture";
import { useLayoutName } from "./names";

/** The two screens there are arrangements for: which ones, and which of them follows something else. */
const SCREENS = {
  wide: { layouts: LAYOUTS, filters: traitsOf(LAYOUTS), follows: OF_THE_INSTANCE },
  phone: { layouts: PHONES, filters: traitsOf(PHONES), follows: SAME },
} as const;
export type Screen = keyof typeof SCREENS;

/** What is chosen now, and choosing another: of a person (`useWideLayout`), or of everyone here. */
export type Kept = Pick<
  ReturnType<typeof useWideLayout>,
  "layout" | "chosen" | "instance" | "choose" | "own"
>;

/**
 * Every arrangement of the home screen: what it looks like, what it is for, and choosing it. With
 * `everyone`, what those who choose nothing have (Administration): a wide screen, which phones follow.
 */
export default function LayoutsWindow({
  opened,
  screen,
  onScreen,
  onClose,
  making = false,
  onMaking,
  everyone,
}: {
  opened: boolean;
  screen: Screen;
  onScreen?: (screen: Screen) => void;
  onClose: () => void;
  /** The address is the one where they are made, and what goes there and back. */
  making?: boolean;
  onMaking?: (on: boolean, screen: Screen) => void;
  everyone?: Kept;
}) {
  const t = useTranslations("settings.layout");
  const to = useTranslations("options.units.home_layout");
  const { look, choice } = useLook();
  const [draft, setDraft] = useState<Draft | null>(null);
  const start = (draft: Draft) => {
    setDraft(draft);
    onMaking?.(true, screen);
  };
  const back = () => {
    setDraft(null);
    onMaking?.(false, screen);
  };
  const made = { draft, start, back, open: making || draft !== null };
  const kept = { screen, made };
  useHoldsEscape(opened, onClose);
  return (
    <LargeWindow
      opened={opened}
      onClose={() => {
        setDraft(null);
        onClose();
      }}
      closeOnEscape={false}
      title={
        <span className="flex flex-col gap-1.5">
          <span className="text-[19px] font-semibold leading-tight tracking-[-0.4px]">
            {made.open ? t(draft?.id ? "make.titleChange" : "make.title") : t("label")}
          </span>
          <span className="block text-xs leading-snug text-muted">{everyone ? to("about") : t("about")}</span>
        </span>
      }
    >
      <div className="flex flex-col gap-4" data-testid="layouts-window">
        <div className="flex flex-wrap items-center justify-between gap-3" hidden={made.open}>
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
        {everyone ? <Choice {...kept} kept={everyone} everyone /> : <Mine key={screen} {...kept} />}
      </div>
    </LargeWindow>
  );
}

/** The choice of the person who is signed in. */
function Mine({ screen, made }: { screen: Screen; made: Making }) {
  const of = { wide: useWideLayout(), phone: usePhoneLayout() };
  return <Choice screen={screen} kept={of[screen]} made={made} />;
}

/** The one being made, in the place of the list. */
interface Making {
  open: boolean;
  draft: Draft | null;
  start: (draft: Draft) => void;
  back: () => void;
}

function Choice(props: { screen: Screen; kept: Kept; made: Making; everyone?: boolean }) {
  return props.made.open ? <Make {...props} /> : <All {...props} />;
}

function Make({
  screen,
  kept,
  made,
  everyone = false,
}: {
  screen: Screen;
  kept: Kept;
  made: Making;
  everyone?: boolean;
}) {
  const tr = useTranslations();
  const notify = useNotify();
  const { keep } = useOwnLayouts();
  // Opened by its address: from what is on screen now.
  const [first] = useState<Draft>(() => made.draft ?? { name: "", made: settingsOf(kept.layout) });
  const take = (choice: string) => {
    kept.choose(choice);
    made.back();
  };
  return (
    <LayoutEditor
      draft={first}
      phone={screen === "phone"}
      named={!everyone}
      own={kept.own}
      saving={keep.isPending}
      error={keep.error ? fieldErrors(keep.error, tr).name : undefined}
      onSave={({ id, name, made }) =>
        everyone
          ? take(instanceChoice(made))
          : keep.mutate(
              { id, name, settings: madeText(made) },
              {
                onSuccess: (one) => {
                  notify.saved();
                  take(ownChoice(one));
                },
                onError: notify.error,
              },
            )
      }
      onUse={take}
      onBack={made.back}
    />
  );
}

function All({
  screen,
  kept,
  made,
  everyone = false,
}: {
  screen: Screen;
  kept: Kept;
  made: Making;
  everyone?: boolean;
}) {
  const t = useTranslations("settings.layout");
  const ta = useTranslations("allRequests");
  const { layouts, filters, follows } = SCREENS[screen];
  const phone = screen === "phone";
  const at = phone ? "phone." : "";
  const { chosen, instance, choose } = kept;
  const nameOf = useLayoutName();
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
          <Own screen={screen} kept={kept} made={made} everyone={everyone} />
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
      {!everyone && <Options made={!!kept.layout.made} />}
      {!everyone && chosen !== follows && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2">
          <p className="m-0 min-w-0 flex-[1_1_260px] text-xs text-muted">
            {t(phone ? "phone.sameAs" : "instanceHas", { name: nameOf(instance, phone) })}
          </p>
          <Button size="xs" variant="default" onClick={() => choose(follows)}>
            {t(phone ? "phone.follow" : "follow")}
          </Button>
        </div>
      )}
    </>
  );
}

/** Making one, first, then those the person made, or the one the administrators did. */
function Own({
  screen,
  kept,
  made,
  everyone,
}: {
  screen: Screen;
  kept: Kept;
  made: Making;
  everyone: boolean;
}) {
  const t = useTranslations("settings.layout");
  const tm = useTranslations("settings.layout.make");
  const nameOf = useLayoutName();
  const sure = useSure();
  const notify = useNotify();
  const { forget } = useOwnLayouts();
  const { layout: shown, own, choose, instance } = kept;
  const phone = screen === "phone";
  const all: { one?: OwnLayout; layout: Layout }[] = own.map((one) => ({
    one,
    layout: layoutFrom(ownChoice(one), madeOf(one.settings), one.name),
  }));
  // What the instance has, made by its administrators: here to be looked at, and to start from.
  if (instance.made) all.unshift({ layout: instance });
  return (
    <ul className="layout-cards" aria-label={tm("yours")} data-testid="layouts-own">
      <li className="layout-card layout-new">
        <h3 className="m-0 text-sm font-semibold">{tm("title")}</h3>
        <div className="layout-new-mark" aria-hidden="true">
          <IconAdjustments size={34} stroke={1.4} />
        </div>
        <p className="m-0 text-xs leading-relaxed text-muted">{tm(everyone ? "aboutForAll" : "about")}</p>
        <Button
          size="xs"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => made.start({ name: "", made: settingsOf(shown) })}
        >
          {tm("start")}
        </Button>
      </li>
      {all.map(({ one, layout }) => {
        const name = nameOf(layout);
        const settings = layout.made!;
        return (
          <LayoutCard
            key={layout.id}
            layout={phone ? onPhone(layout) : layout}
            phone={phone}
            name={name}
            hint={tm(one ? "ownHint" : "ofAdministratorsHint")}
            current={layout.id === shown.id}
            everyone={everyone}
            ofInstance={!one}
            onChoose={() => choose(one ? layout.id : phone ? SAME : OF_THE_INSTANCE)}
            menu={
              <Menu position="bottom-end" withinPortal>
                <Tooltip label={tm("more", { name })}>
                  <Menu.Target>
                    <ActionIcon variant="subtle" color="gray" size="sm" aria-label={tm("more", { name })}>
                      <IconDots size={16} aria-hidden="true" />
                    </ActionIcon>
                  </Menu.Target>
                </Tooltip>
                <Menu.Dropdown>
                  {(one || everyone) && (
                    <Menu.Item
                      leftSection={<IconPencil size={15} aria-hidden="true" />}
                      onClick={() => made.start({ id: one?.id, name: one?.name ?? "", made: settings })}
                    >
                      {tm("change")}
                    </Menu.Item>
                  )}
                  <Menu.Item
                    leftSection={<IconCopy size={15} aria-hidden="true" />}
                    onClick={() => made.start({ name: "", made: settings })}
                  >
                    {tm("copy")}
                  </Menu.Item>
                  {one && (
                    <Menu.Item
                      color="red"
                      leftSection={<IconTrash size={15} aria-hidden="true" />}
                      onClick={() =>
                        void sure("homeLayout", { name }, () =>
                          forget.mutate(one.id, { onError: notify.error }),
                        )
                      }
                    >
                      {tm("delete")}
                    </Menu.Item>
                  )}
                </Menu.Dropdown>
              </Menu>
            }
          />
        );
      })}
    </ul>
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
function Options({ made }: { made: boolean }) {
  const t = useTranslations("settings.layout");
  const steps = useTranslations("settings.stepsOpen");
  const [sphere, setSphere] = useSphere();
  const [preview, setPreview] = useHologram();
  const [open, setOpen] = useStepsOpen();
  return (
    <fieldset className="m-0 flex flex-col gap-3 rounded-2xl border border-line bg-surface p-4">
      <legend className="px-1.5 text-[13px] font-semibold">{t("options")}</legend>
      {/* One somebody made says itself whether it has them. */}
      {!made && (
        <Switch
          label={t("sphere.label")}
          description={t("sphere.help")}
          checked={sphere}
          onChange={(e) => setSphere(e.currentTarget.checked)}
        />
      )}
      <Switch
        label={t("preview.label")}
        description={t("preview.help")}
        checked={preview}
        onChange={(e) => setPreview(e.currentTarget.checked)}
      />
      {!made && (
        <Switch
          label={steps("label")}
          description={steps("help")}
          checked={open}
          onChange={(e) => setOpen(e.currentTarget.checked)}
        />
      )}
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
  menu,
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
  /** What else is done with it. */
  menu?: React.ReactNode;
  onChoose: () => void;
  onLarge?: () => void;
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
        <h3 className="m-0 min-w-0 flex-1 text-sm font-semibold [overflow-wrap:anywhere]" dir="auto">
          {name}
        </h3>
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
        {menu}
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
