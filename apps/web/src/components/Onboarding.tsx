"use client";

import { Button, Modal, Progress, SegmentedControl } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { offers, opens } from "@/lib/access";
import {
  useEmbeddingSettings,
  useHardware,
  useInstanceSettings,
  useMe,
  useSandboxSettings,
  useUpdateMe,
  type InstanceSettings,
} from "@/lib/api";
import { tour, tourDone, useGuide } from "@/lib/guide";
import { isBusy } from "@/lib/embeddingModels";
import { useUi } from "@/lib/store";
import { useFormOpen } from "./FormModal";
import { InstallCountQuestion, useUncounted } from "./panels/InstallCount";
import { OptionCard } from "./panels/OptionsSettings";
import { BrowserQuestion } from "./panels/SandboxSettings";
import { sections } from "./panels/SettingsPanel";

type Mode = "simple" | "advanced";

type Step = {
  /** A settings section. */
  id: string;
  advanced?: boolean;
  /** Also in the simple mode as long as nobody chose, neither the installer nor in Administration. */
  open?: "search" | "memory" | "browser" | "count";
};

/**
 * Steps are settings sections: whatever is chosen here stays editable in Settings. Those of
 * Administration are for the roles that allow them.
 */
const STEPS: Step[] = [
  { id: "general" },
  { id: "autonomy" },
  { id: "features" },
  { id: "brief" },
  { id: "models" },
  { id: "services", advanced: true, open: "search" },
  { id: "memory", advanced: true, open: "memory" },
  { id: "voice", advanced: true },
  { id: "budgets", advanced: true },
  { id: "permissions", advanced: true },
  { id: "connections", advanced: true },
  { id: "apis", advanced: true },
  { id: "mcp", advanced: true },
  { id: "email", advanced: true },
  { id: "storage", advanced: true },
  { id: "locations", advanced: true },
  { id: "instance", advanced: true, open: "browser" },
  { id: "outgoing", advanced: true },
  { id: "notifications" },
  { id: "security" },
  { id: "updates", advanced: true, open: "count" },
];

const searchChosen = (s: InstanceSettings) =>
  s.groups.some((g) => g.settings.some((u) => u.id === "web_search" && u.source !== "default"));

const BROWSER_SETTINGS = ["browser_engine", "helpers_browser"];
const browserChosen = (s: InstanceSettings) =>
  s.groups.some((g) => g.settings.some((u) => BROWSER_SETTINGS.includes(u.id) && u.source !== "default"));

/**
 * What nobody has chosen yet on this server. Decided once, when the assistant has what it needs: a step
 * does not go away under the person who has just answered it.
 */
function useUnanswered(shown: boolean): Record<NonNullable<Step["open"]>, boolean> {
  const role = useMe().data?.role;
  const settings = useInstanceSettings(shown && opens(role, "services")).data;
  const memory = useEmbeddingSettings(shown && opens(role, "memory")).data;
  const sandbox = useSandboxSettings(shown && opens(role, "instance")).data;
  const uncounted = useUncounted(shown);
  const [found, setFound] = useState<Partial<Record<NonNullable<Step["open"]>, boolean>>>({});
  if (settings && found.search === undefined) setFound({ ...found, search: !searchChosen(settings) });
  else if (memory && found.memory === undefined)
    // A model on its way (the installer asked for it) is an answer too.
    setFound({ ...found, memory: !memory.state.model && !memory.local.models.some(isBusy) });
  else if (settings && sandbox && found.browser === undefined)
    // Only where the sandbox can have one.
    setFound({
      ...found,
      browser: !sandbox.chosen && !browserChosen(settings) && !!sandbox.controller?.browsers.length,
    });
  else if (uncounted !== undefined && found.count === undefined) setFound({ ...found, count: uncounted });
  return {
    search: found.search ?? false,
    memory: found.memory ?? false,
    browser: found.browser ?? false,
    count: found.count ?? false,
  };
}

/** The setup assistant (first visit, reopened from My Bragnan → Assistant): simple or advanced. */
export default function Onboarding() {
  const t = useTranslations("onboarding");
  const tSettings = useTranslations("settings");
  const tOptions = useTranslations("options");
  const tCommon = useTranslations("common");
  const open = useUi((s) => s.onboardingOpen);
  const setOpen = useUi((s) => s.setOnboardingOpen);
  const startGuide = useGuide((s) => s.start);
  const me = useMe();
  const update = useUpdateMe();
  const formOpen = useFormOpen();
  const [mode, setMode] = useState<Mode>("simple");
  const [current, setCurrent] = useState("general");
  const unanswered = useUnanswered(open);
  const steps = STEPS.filter(
    (s) =>
      (mode === "advanced" || !s.advanced || (s.open && unanswered[s.open])) &&
      opens(me.data?.role, s.id) &&
      offers(me.data, s.id),
  );
  // Switching modes keeps the section on screen when the new mode has it.
  const at = Math.max(
    0,
    steps.findIndex((s) => s.id === current),
  );
  const step = steps[at]!;
  const Section = sections[step.id]!;
  // The advanced mode has the whole section, where the same choice is.
  const browserAlone = step.open === "browser" && mode === "simple";
  const last = at === steps.length - 1;

  const close = () => {
    setOpen(false);
    setCurrent("general");
    if (me.data && !me.data.user.onboarding_done) {
      update.mutate({ onboarding_done: true });
      if (!tourDone()) startGuide(tour);
    }
  };

  return (
    <Modal
      opened={open}
      onClose={close}
      closeOnEscape={!formOpen}
      size="xl"
      radius="lg"
      closeButtonProps={{ "aria-label": tCommon("close") }}
      title={<span className="text-lg font-semibold">{t("title")}</span>}
    >
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <SegmentedControl
            aria-label={t("mode.label")}
            value={mode}
            onChange={(v) => setMode(v as Mode)}
            data={[
              { value: "simple", label: t("mode.simple") },
              { value: "advanced", label: t("mode.advanced") },
            ]}
          />
          <span className="text-xs text-muted">{t(`mode.hint.${mode}`)}</span>
        </div>
        <Progress
          value={((at + 1) / steps.length) * 100}
          size="sm"
          aria-label={t("progress", { at: at + 1, total: steps.length })}
        />
        <h3 className="m-0 text-base font-semibold" aria-live="polite">
          {t("progress", { at: at + 1, total: steps.length })} ·{" "}
          {step.open === "search" || step.open === "count"
            ? tOptions(`units.${step.open === "search" ? "web_search" : "install_count"}.name`)
            : browserAlone
              ? tSettings("sandbox.browser.label")
              : tSettings(`tabs.${step.id}`)}
        </h3>
        {at === 0 && <p className="m-0 text-sm text-muted">{t("intro")}</p>}
        {step.id === "models" && <Recommendation />}
        {step.open && step.open !== "count" && (step.open !== "browser" || browserAlone) && (
          <p className="m-0 text-sm">{t(`why.${step.open}`)}</p>
        )}
        <div className="min-h-[200px]">
          {step.open === "search" ? (
            <OptionCard id="services" only="web_search" />
          ) : step.open === "count" ? (
            <InstallCountQuestion />
          ) : browserAlone ? (
            <BrowserQuestion />
          ) : (
            <Section />
          )}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
          <Button variant="subtle" onClick={close}>
            {t("later")}
          </Button>
          <div className="flex gap-2">
            {at > 0 && (
              <Button variant="default" onClick={() => setCurrent(steps[at - 1]!.id)}>
                {t("back")}
              </Button>
            )}
            <Button onClick={() => (last ? close() : setCurrent(steps[at + 1]!.id))}>
              {last ? t("finish") : t("next")}
            </Button>
          </div>
        </div>
        <p className="m-0 text-xs text-muted">{t("reopen")}</p>
      </div>
    </Modal>
  );
}

/** Local or hosted models, from this server's memory; costs are never implied. */
function Recommendation() {
  const t = useTranslations("onboarding.recommend");
  const hardware = useHardware();
  const h = hardware.data;
  if (!h) return null;
  const fit = ["comfortable", "small", "unlikely"].includes(h.local_models) ? h.local_models : "unlikely";
  return (
    <section
      aria-labelledby="onboarding-recommendation"
      className="flex flex-col gap-1 rounded-xl border border-accent/40 bg-bg px-4 py-3 text-sm"
    >
      <strong id="onboarding-recommendation">{t(`${fit}.title`)}</strong>
      <p className="m-0">{t(`${fit}.body`)}</p>
      {h.memory_total_mb != null && h.cpu_threads != null && (
        <p className="m-0 text-xs text-muted">
          {t("machine", { memory: Math.round(h.memory_total_mb / 1024), threads: h.cpu_threads })}
        </p>
      )}
      <p className="m-0 text-xs text-muted">{t("cost")}</p>
    </section>
  );
}
