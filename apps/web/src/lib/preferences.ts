"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useNotify } from "@/components/panels/ui";
import { accentOf } from "@bragnan/client/accents";
import { api, keys, useMe } from "./api";
import { layoutOf, OF_THE_INSTANCE, phoneLayoutOf, SAME, withSphere, type OwnLayout } from "./layouts";
import { usePhone } from "./screen";

type Me = Schemas["MeDto"];
type Preferences = Me["user"]["preferences"];

/**
 * A choice of how things are shown, kept with the account (ADR-0092): it changes at once here, then
 * on every other device. Goes back, and says why, when the server refuses it.
 */
function usePreference<K extends keyof Preferences>(
  name: K,
  otherwise: Preferences[K],
): [Preferences[K], (value: Preferences[K], options?: { onSuccess?: () => void }) => void] {
  const value = useMe().data?.user.preferences?.[name] ?? otherwise;
  const save = useSavePreferences();
  return [value, (value, options) => save({ [name]: value } as Partial<Preferences>, options)];
}

/** Changes several of them at once. */
export function useSavePreferences() {
  const qc = useQueryClient();
  const notify = useNotify();
  const save = useMutation({
    mutationFn: (preferences: Partial<Preferences>) =>
      // Kept even when the page is left at once.
      unwrap(api.PATCH("/api/v1/me", { body: { preferences }, keepalive: true })),
    onMutate: async (preferences) => {
      await qc.cancelQueries({ queryKey: keys.me });
      const before = qc.getQueryData<Me>(keys.me);
      if (before)
        qc.setQueryData<Me>(keys.me, {
          ...before,
          user: { ...before.user, preferences: { ...before.user.preferences, ...preferences } },
        });
      return { before };
    },
    onSuccess: (me) => qc.setQueryData(keys.me, me),
    onError: (error, _, context) => {
      if (context?.before) qc.setQueryData(keys.me, context.before);
      notify.error(error);
    },
  });
  return save.mutate;
}

/** Whether the steps of a finished request show at the top of its answer: an arrangement somebody made says it. */
export function useStepsOpen(): [boolean, (open: boolean) => void] {
  const { made } = useShownLayout();
  const [open, setOpen] = usePreference("steps_open", false);
  return [made ? made.steps === "open" : open, setOpen];
}

/** The features whose screens are out of this person's own menus (ADR-0238). */
export const useHiddenFeatures = () => usePreference("hidden_features", []);

/** Whether the cards of the requests are unfolded beside the sphere. */
export const useCardsOpen = () => usePreference("cards_open", true);

/** Whether private conversations have a card among the others: the server gives the cards accordingly. */
export function useCardsPrivate(): [boolean, (shown: boolean) => void] {
  const qc = useQueryClient();
  const [shown, set] = usePreference("cards_private", true);
  return [
    shown,
    (value) => set(value, { onSuccess: () => void qc.invalidateQueries({ queryKey: ["runs", "board"] }) }),
  ];
}

/** Whether the sphere projects what the assistant is doing (ADR-0126). */
export const useHologram = () => usePreference("hologram", true);

/** Whether a right-click opens the menu of Bragnan (ADR-0275), or that of the browser. */
export const useRightClick = () => usePreference("right_click", true);

/** How the home screen is arranged on a wide screen (ADR-0156): on screen, as chosen, and for who chose nothing. */
export function useWideLayout() {
  const { home_layout: of, layouts: own = NO_LAYOUTS } = useMe().data ?? {};
  const [chosen, choose] = usePreference("layout", OF_THE_INSTANCE);
  return { layout: layoutOf(chosen, of, own), chosen, instance: layoutOf(of, of), choose, own };
}
const NO_LAYOUTS: OwnLayout[] = [];

/** Keeping, changing and deleting those a person makes (ADR-0259). */
export function useOwnLayouts() {
  const qc = useQueryClient();
  const change = (to: (own: OwnLayout[]) => OwnLayout[]) =>
    qc.setQueryData<Me>(keys.me, (me) => me && { ...me, layouts: to(me.layouts) });
  const keep = useMutation({
    mutationFn: ({ id, ...body }: Omit<OwnLayout, "id"> & { id?: string }) =>
      id
        ? unwrap(api.PUT("/api/v1/me/layouts/{id}", { params: { path: { id } }, body }))
        : unwrap(api.POST("/api/v1/me/layouts", { body })),
    onSuccess: (one) =>
      change((own) =>
        own.some((l) => l.id === one.id) ? own.map((l) => (l.id === one.id ? one : l)) : [...own, one],
      ),
  });
  const forget = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/layouts/{id}", { params: { path: { id } } })),
    // Where it was chosen, the one of the instance is back: the server says it.
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.me }),
  });
  return { keep, forget };
}
/** The same on a phone, which follows the wide screen until the person says otherwise. */
export function usePhoneLayout() {
  const { layout: wide, own } = useWideLayout();
  const [chosen, choose] = usePreference("layout_phone", SAME);
  return {
    layout: phoneLayoutOf(chosen, wide, own),
    chosen,
    instance: phoneLayoutOf(SAME, wide),
    choose,
    own,
  };
}
/** How the home screen is arranged on this screen. */
export function useShownLayout() {
  const wide = useWideLayout().layout;
  const small = usePhoneLayout().layout;
  return usePhone() ? small : wide;
}

/** The page that opens when the person comes to Bragnan (ADR-0260), by its id; empty for the home screen. */
export const useFirstPage = () => usePreference("first_page", "");

/** The colour of the interface (ADR-0258): on screen, as chosen, and for who chose nothing. */
export function useAccentChoice() {
  const of = useMe().data?.accent;
  const [chosen, choose] = usePreference("accent", OF_THE_INSTANCE);
  return { accent: accentOf(chosen, of), chosen, instance: accentOf(of), choose };
}

/** Whether the sphere is on it: as it is arranged, until the person says otherwise. */
export function useSphere(): [boolean, (on: boolean) => void] {
  const layout = useShownLayout();
  const [said, say] = usePreference("sphere", "layout");
  return [withSphere(layout, said), (on) => say(on === layout.sphere ? "layout" : on ? "on" : "off")];
}

/** The rows of the avatar's menu that also have a button in the bar at the top (`lib/shortcuts.ts`). */
export const useShortcuts = () => usePreference("header", NONE);
const NONE: string[] = [];

/** How long the card of a request that ended stays once read, in hours: what the server takes. 0: for good. */
export const CARD_HOURS = [1, 6, 24, 72, 168, 720, 2160, 0] as const;
export const useCardHours = () => usePreference("cards_hours", 0);

/** What Bragnan does with what it learns: as the instance decides, or more careful. */
export const LEARNING = ["instance", "propose", "off"] as const;
export const useLearning = () => usePreference("learning", "instance");

/** Whether requests are filed under topics by themselves (ADR-0116). */
export const TOPIC_FILING = ["instance", "auto", "propose", "off"] as const;
export const useTopicFiling = () => usePreference("topics", "instance");

/** Whether Bragnan proposes what they could have chosen (ADR-0230). */
export const useAdvice = () => usePreference("advice", true);

/** Which of their requests stop while an urgent one works (ADR-0172). */
export const useUrgentRule = () => usePreference("urgent", "all");

/** Whether their requests work together (ADR-0173). */
export const useTogether = () => usePreference("together", true);

/** Whether the helpers of one request tell each other what they find (ADR-0188). */
export const useHelpersTalk = () => usePreference("helpers_talk", true);

/** Whether what the person corrects by hand teaches Bragnan (ADR-0134), and what of it does. */
export const useCorrectionsOn = () => usePreference("corrections", true);
export const CORRECTION_KINDS = [
  "topics",
  "files",
  "tasks",
  "drafts",
  "approvals",
  "notifications",
  "limits",
] as const;
export type CorrectionKind = (typeof CORRECTION_KINDS)[number];
export const useLearnsFrom = (kind: CorrectionKind) => usePreference(`corrections_${kind}`, true);

/** How many times a request may go on by itself at a limit of the instance (ADR-0223). 0: it waits. */
export const GO_ON_TIMES = [0, 1, 2, 3, 5, 10] as const;
export const useGoOnAlone = () => usePreference("go_on_alone", 0);

/** Whether what Bragnan makes and what is sent to it have a folder each (ADR-0228). */
export const usePutAway = () => usePreference("sort_files", true);

/** What Bragnan does when it looks over the memory (ADR-0191). */
export const MEMORY_TIDY = ["propose", "apply", "off"] as const;
export const useMemoryTidy = () => usePreference("memory_tidy", "propose");

/** How often it is looked over (ADR-0256). */
export const MEMORY_TIDY_EVERY = ["day", "week", "month"] as const;
export const useMemoryTidyEvery = () => usePreference("memory_tidy_every", "day");

/** What Bragnan does with what it finds when it reads the day again at night (ADR-0256). */
export const MEMORY_REREAD = ["apply", "propose", "off"] as const;
export const useMemoryReread = () => usePreference("memory_reread", "apply");

/** The most the memory spends by itself in a day, in hundredths of the currency. 0: as the instance. */
export const MEMORY_DAILY = [0, 2, 5, 10, 20, 50, 100, 500] as const;
export const useMemoryDaily = () => usePreference("memory_daily", 0);

/** Where a weighty action that nobody is asked about is looked at once more (ADR-0195). */
export const SECOND_OPINION = ["free", "always", "never"] as const;
export const useSecondOpinion = () => usePreference("second_opinion", "free");

/** Whether personal data is taken out of what is sent to models, and which words besides (ADR-0197). */
export const useHidePersonal = () => usePreference("hide_personal", false);
export const useHiddenWords = () => usePreference("hidden_words", NONE);
/** Whether online models may read what the person's phone says of their health (ADR-0217). */
export const useHealthOnline = () => usePreference("health_online", false);
/** What the server takes (`crates/core/src/personal.rs`). */
export const HIDDEN_WORDS = { most: 100, shortest: 2, longest: 80 } as const;

/** Whether Bragnan proposes better automations and repairs their programs (ADR-0194). */
export const useAutomationCare = () => usePreference("automation_care", true);

/** Whether code Bragnan writes to be kept is given with its tests (ADR-0294). */
export const useTestedCode = () => usePreference("tested_code", true);

/** Whether Bragnan begins by itself the tasks the person leaves to it (ADR-0163). */
export const useTasksAlone = () => usePreference("tasks_alone", true);
