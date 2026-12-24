"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { useReducedMotion } from "@mantine/hooks";
import {
  IconAlertTriangle,
  IconApi,
  IconApps,
  IconBrain,
  IconBulb,
  IconCalculator,
  IconCalendar,
  IconCheck,
  IconChevronLeft,
  IconChevronRight,
  IconChevronsLeft,
  IconChevronsRight,
  IconCode,
  IconCoin,
  IconDatabase,
  IconDeviceDesktop,
  IconFile,
  IconFileText,
  IconBrandGithub,
  IconKey,
  IconListCheck,
  IconMail,
  IconMapPin,
  IconMessage,
  IconPencil,
  IconPhoto,
  IconPhotoSpark,
  IconPlayerPause,
  IconPlayerStop,
  IconPuzzle,
  IconRepeat,
  IconScale,
  IconSearch,
  IconSparkles,
  IconTool,
  IconUser,
  IconUsers,
  IconWorld,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { currentStage, type PlanIcon, type Stage, type StageState } from "@/lib/runSteps";
import { useToolTitle, type ToolGroup } from "@/lib/tools";

const PLAN: Record<PlanIcon, Icon> = {
  search: IconSearch,
  read: IconFileText,
  write: IconPencil,
  think: IconBulb,
  compare: IconScale,
  calculate: IconCalculator,
  calendar: IconCalendar,
  task: IconListCheck,
  mail: IconMail,
  message: IconMessage,
  file: IconFile,
  web: IconWorld,
  code: IconCode,
  person: IconUser,
  place: IconMapPin,
  money: IconCoin,
  image: IconPhoto,
  data: IconDatabase,
  app: IconApps,
  check: IconCheck,
};

const ACTIONS: Record<ToolGroup | "installed" | "helper", Icon> = {
  general: IconSparkles,
  memory: IconBrain,
  tasks: IconListCheck,
  calendar: IconCalendar,
  mail: IconMail,
  files: IconFile,
  web: IconWorld,
  creation: IconPhotoSpark,
  automations: IconRepeat,
  vault: IconKey,
  code: IconCode,
  github: IconBrandGithub,
  computers: IconDeviceDesktop,
  apps: IconApps,
  apis: IconApi,
  workshop: IconTool,
  installed: IconPuzzle,
  helper: IconUsers,
};

const MARK: Partial<Record<StageState, Icon>> = {
  done: IconCheck,
  failed: IconAlertTriangle,
  paused: IconPlayerPause,
  stopped: IconPlayerStop,
};

/** The words and the icon of a step: the agent's own for its plan, ours for the rest. */
export function useStageWords(): (stage: Stage) => { title: string; about: string | null; icon: Icon } {
  const t = useTranslations("run.stage");
  const groups = useTranslations("tools.groups");
  const toolTitle = useToolTitle();
  return ({ from }) => {
    switch (from.kind) {
      case "understand":
        return { title: t("understand"), about: t("understandAbout"), icon: IconBrain };
      case "answer":
        return { title: t("answer"), about: t("answerAbout"), icon: IconMessage };
      case "plan":
        return {
          title: from.title,
          about: from.about,
          icon: from.icon ? PLAN[from.icon] : IconSparkles,
        };
      case "actions": {
        const { group, steps } = from;
        const names = [...new Set(steps.map((s) => toolTitle(s.tool, s.title)))];
        return {
          title: group === "helper" ? t("helper") : names.length === 1 ? names[0]! : groups(group),
          about: names.length > 1 ? names.join(", ") : null,
          icon: ACTIONS[group],
        };
      }
    }
  };
}

/** The side a row scrolls to: positions are negative where lines are read from right to left. */
const side = (row: HTMLElement) => (getComputedStyle(row).direction === "rtl" ? -1 : 1);

/** How long the steps stay where the person moved them before they follow the request again. */
const HANDS_OFF = 8000;

/**
 * The steps a request goes through, side by side above its answer: as many as fit (six at most),
 * the others a swipe or a button away. They follow the step the request is at, except while
 * somebody is looking at others. A step opens the details of the request.
 */
export function RunSteps({ stages, onOpen }: { stages: readonly Stage[]; onOpen: () => void }) {
  const t = useTranslations("run.stage");
  const words = useStageWords();
  const still = useReducedMotion();
  const row = useRef<HTMLOListElement>(null);
  const touched = useRef(0);
  // The first step the buttons beside the row are taking it to, until it is there: a second click
  // counts from where the row is going, not from where it has got to.
  const aim = useRef<number | null>(null);
  const at = currentStage(stages);
  // Which ones are out of sight, on each side.
  const [hidden, setHidden] = useState({ before: 0, after: 0 });

  useEffect(() => {
    const el = row.current;
    if (!el) return;
    const look = () => {
      const width = el.firstElementChild?.clientWidth ?? 0;
      if (!width) return;
      const before = Math.round(Math.abs(el.scrollLeft) / width);
      const after = Math.max(0, stages.length - before - Math.round(el.clientWidth / width));
      if (before === aim.current) aim.current = null;
      setHidden((h) => (h.before === before && h.after === after ? h : { before, after }));
    };
    look();
    const sizes = new ResizeObserver(look);
    sizes.observe(el);
    el.addEventListener("scroll", look, { passive: true });
    return () => {
      sizes.disconnect();
      el.removeEventListener("scroll", look);
    };
  }, [stages.length]);

  const show = (index: number) => {
    const el = row.current;
    const item = el?.children[index] as HTMLElement | undefined;
    if (!el || !item) return;
    el.scrollTo({ left: side(el) * index * item.clientWidth, behavior: still ? "instant" : "smooth" });
  };

  const overflows = hidden.before + hidden.after > 0;

  // The step the request is at comes to the middle by itself, again when the buttons beside the row
  // take some of its width. The row stops on a whole step: never half of one at each end.
  useEffect(() => {
    const el = row.current;
    const item = el?.children[at] as HTMLElement | undefined;
    if (!el || !item || Date.now() - touched.current < HANDS_OFF || el.contains(document.activeElement))
      return;
    aim.current = null;
    const fit = Math.round(el.clientWidth / item.clientWidth);
    const first = Math.max(0, at - Math.floor(fit / 2));
    el.scrollTo({ left: side(el) * first * item.clientWidth, behavior: still ? "instant" : "smooth" });
  }, [at, stages.length, overflows, still]);

  const hold = () => (touched.current = Date.now());
  // Moved by hand: the row goes where the hand takes it.
  const byHand = () => {
    hold();
    aim.current = null;
  };
  const page = () => stages.length - hidden.before - hidden.after;
  const move = (to: number) => {
    hold();
    const first = Math.min(Math.max(0, to), Math.max(0, stages.length - page()));
    aim.current = first === hidden.before ? null : first;
    show(first);
  };
  const turn = (pages: number) => move((aim.current ?? hidden.before) + pages * page());

  return (
    <div className="run-steps" data-testid="run-stages" data-overflows={overflows || undefined}>
      {overflows && (
        <Turn
          icons={[IconChevronLeft, IconChevronsLeft]}
          labels={[t("previous"), t("first")]}
          off={hidden.before === 0}
          onTurn={() => turn(-1)}
          onEnd={() => move(0)}
        />
      )}
      <ol
        ref={row}
        aria-label={t("label")}
        onPointerDown={byHand}
        onWheel={byHand}
        onTouchMove={byHand}
        style={{ "--count": stages.length } as CSSProperties}
      >
        {stages.map((stage, i) => {
          const { title, about, icon: StageIcon } = words(stage);
          const Mark = MARK[stage.state];
          const state = t(`state.${stage.state}`);
          return (
            <li key={stage.id} data-state={stage.state} aria-current={i === at ? "step" : undefined}>
              <Tooltip
                label={about ? `${title}: ${about}` : title}
                multiline
                maw={260}
                events={{ hover: true, focus: true, touch: false }}
              >
                {/* Named by all it shows, then its state: people who speak to their device say what they see. */}
                <button
                  type="button"
                  onClick={onOpen}
                  aria-label={`${about ? `${title} ${about}` : title}, ${state}`}
                >
                  <span className="run-step-icon" aria-hidden="true">
                    <StageIcon size={24} stroke={1.5} />
                    {Mark && (
                      <span className="run-step-mark">
                        <Mark size={11} stroke={3} />
                      </span>
                    )}
                  </span>
                  <span className="run-step-title">{title}</span>
                  {/* The space keeps the last word of one line and the first of the next apart when read. */}
                  {about && (
                    <>
                      {" "}
                      <span className="run-step-about">{about}</span>
                    </>
                  )}
                </button>
              </Tooltip>
            </li>
          );
        })}
      </ol>
      {overflows && (
        <Turn
          icons={[IconChevronRight, IconChevronsRight]}
          labels={[t("next"), t("last")]}
          off={hidden.after === 0}
          onTurn={() => turn(1)}
          onEnd={() => move(stages.length - 1)}
        />
      )}
    </div>
  );
}

/** One page of the steps, and under it, the end: gone once there (the steps do not go round). */
function Turn({
  icons: [One, End],
  labels: [one, end],
  off,
  onTurn,
  onEnd,
}: {
  icons: [Icon, Icon];
  labels: [string, string];
  off: boolean;
  onTurn: () => void;
  onEnd: () => void;
}) {
  return (
    <div className="run-steps-turn">
      {!off && (
        <>
          <Tooltip label={one}>
            <ActionIcon variant="default" radius="xl" size={30} aria-label={one} onClick={onTurn}>
              <One size={17} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
          <Tooltip label={end}>
            <ActionIcon variant="subtle" color="gray" radius="xl" size={24} aria-label={end} onClick={onEnd}>
              <End size={15} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </>
      )}
    </div>
  );
}
