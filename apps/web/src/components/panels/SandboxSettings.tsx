"use client";

import { Button, Loader, SegmentedControl, Switch, Textarea } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import {
  type FeatureRequest,
  type SandboxFeature,
  type SandboxFeatures,
  useAnswerFeatureRequests,
  useFeatureRequests,
  useSandboxSettings,
  useSetSandboxFeatures,
  useSetSandboxSites,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, GuideLink, InfoBadge, Explained } from "../Explain";
import { useSizes } from "./localModels/Rating";
import { OwnBrowserImage, SandboxBrowsers } from "./SandboxBrowsers";
import { SandboxLimits } from "./SandboxLimits";
import { Card, PanelSkeleton, useNotify } from "./ui";
import { saidHere } from "@/lib/errors";

type Feature = keyof SandboxFeatures;

/** Each feature, and what the sandbox's controller needs to offer it. */
const FEATURES: { id: Feature; needs: "network" | "browser_image" | "build_image" | "workshop_image" }[] = [
  { id: "internet", needs: "network" },
  // These images are downloaded when the feature is turned on: their name is enough.
  { id: "browser", needs: "browser_image" },
  { id: "app_builds", needs: "build_image" },
  { id: "workshop", needs: "workshop_image" },
];

/** Administration → Instance: the code sandbox's optional features, for everyone (ADR-0045). */
export function SandboxSettings() {
  const t = useTranslations("settings.sandbox");
  const ts = useTranslations("server");
  const settings = useSandboxSettings();
  const save = useSetSandboxFeatures();
  const sure = useSure();
  const openSettings = useUi((x) => x.openSettings);
  const notify = useNotify();
  if (!settings.data) return <PanelSkeleton />;
  const s = settings.data;
  if (!s.configured) {
    return (
      <Card id="sandbox-title" title={t("title")} intro={t("notConfigured")}>
        <Requests />
        <Button size="compact-sm" className="self-start" onClick={() => openSettings("server")}>
          {ts("open")}
        </Button>
        <p className="m-0 text-xs text-muted">{t("notConfiguredHow")}</p>
        <GuideLink page="docs/operations/sandbox" />
      </Card>
    );
  }
  const controller = s.controller ?? null;
  const change = (id: Feature, value: boolean) => {
    const next: SandboxFeatures = { ...s.features, [id]: value };
    // The browser reaches pages through the sandbox's internet access.
    if (id === "internet" && !value) next.browser = false;
    if (id === "browser" && value) next.internet = true;
    save.mutate(next, { onError: notify.error, onSuccess: () => notify.saved() });
  };
  const isolation = controller ? (
    <InfoBadge
      info={controller.isolation === "gvisor" ? t("gvisorInfo") : t("containerInfo")}
      variant="light"
      color={controller.isolation === "gvisor" ? "accent" : "yellow"}
    >
      {controller.isolation === "gvisor" ? t("gvisor") : t("container")}
    </InfoBadge>
  ) : (
    <InfoBadge info={t("unreachableInfo")} variant="light" color="red">
      {t("unreachable")}
    </InfoBadge>
  );
  return (
    <Card id="sandbox-title" title={t("title")} intro={t("intro")} actions={isolation}>
      <Requests />
      <div className="flex flex-col gap-3">
        {FEATURES.map((f) => {
          const missing = controller !== null && !controller[f.needs];
          const image = f.needs === "network" ? null : controller?.[f.needs];
          return (
            <div key={f.id} className="flex flex-col gap-1">
              <Switch
                label={t(`${f.id}.label`)}
                description={missing ? t(`${f.id}.missing`) : t(`${f.id}.hint`)}
                checked={s.features[f.id]}
                data-reason-shown
                disabled={save.isPending || (missing && !s.features[f.id])}
                onChange={(e) => {
                  const on = e.currentTarget.checked;
                  void sure(on ? "sandboxOn" : "sandboxOff", { name: t(`${f.id}.label`) }, () =>
                    change(f.id, on),
                  );
                }}
              />
              {f.id !== "internet" && s.features[f.id] && image && (
                <FeatureImage feature={f.id} state={image.state} error={image.error} />
              )}
              {f.id === "browser" && s.features.browser && controller?.browser_image && (
                <div className="mt-2">
                  {controller.browsers.length > 0 ? (
                    <SandboxBrowsers browsers={controller.browsers} />
                  ) : (
                    <OwnBrowserImage />
                  )}
                </div>
              )}
            </div>
          );
        })}
        {controller !== null && FEATURES.some((f) => !controller[f.needs]) && (
          <GuideLink page="docs/operations/sandbox#settings" />
        )}
        {s.features.workshop && controller?.capacity && controller.workshop_image && !s.limits && (
          <Capacity
            workshops={controller.capacity.workshops}
            memory={controller.capacity.workshop_memory_mb}
            disk={controller.capacity.workshop_disk_mb}
          />
        )}
        {!s.chosen && <p className="m-0 text-xs text-muted">{t("initial")}</p>}
        {s.limits && <SandboxLimits report={s.limits} features={s.features} />}
        {s.features.internet && (
          <Sites
            key={(s.sites ?? ["*all*"]).join("\n")}
            sites={s.sites ?? null}
            ceiling={controller?.sites ?? null}
          />
        )}
      </div>
    </Card>
  );
}

/** Whether the assistant has a browser, which one, and that of its helpers: a step of the setup assistant. */
export function BrowserQuestion() {
  const t = useTranslations("settings.sandbox");
  const s = useSandboxSettings().data;
  const save = useSetSandboxFeatures();
  const notify = useNotify();
  if (!s) return <PanelSkeleton />;
  const on = s.features.browser;
  return (
    <div className="flex flex-col gap-3">
      <Switch
        label={t("browser.label")}
        description={t("browser.hint")}
        checked={on}
        disabled={save.isPending}
        onChange={(e) => {
          const browser = e.currentTarget.checked;
          // It reaches pages through the sandbox's internet access.
          save.mutate(
            { ...s.features, browser, internet: browser || s.features.internet },
            { onError: notify.error, onSuccess: () => notify.saved() },
          );
        }}
      />
      {on && s.controller && s.controller.browsers.length > 0 && (
        <SandboxBrowsers browsers={s.controller.browsers} />
      )}
    </div>
  );
}

/** What open workshops may take of this server, at most. */
function Capacity({ workshops, memory, disk }: { workshops: number; memory: number; disk: number }) {
  const t = useTranslations("settings.sandbox");
  const { bytes } = useSizes();
  return (
    <p className="m-0 text-xs text-muted">
      {t("capacity", { count: workshops, memory: bytes(memory * 2 ** 20), disk: bytes(disk * 2 ** 20) })}
    </p>
  );
}

/** The section that sets up what no switch turns on (`Feature::set_up_in` on the server). */
const SET_UP_IN: Partial<Record<SandboxFeature, "server" | "services" | "chatApps" | "kits" | "providers">> =
  {
    code: "server",
    search: "services",
    voice: "server",
    chat_app: "chatApps",
    kit: "kits",
    images: "providers",
    videos: "providers",
    music: "providers",
    sounds: "providers",
    speech: "providers",
  };

/** The features that are a switch of the sandbox have their name there; the others are here. */
type Switch = "internet" | "browser" | "app_builds" | "workshop";
const isSwitch = (f: Exclude<SandboxFeature, "code">): f is Switch => !(f in SET_UP_IN);

/** Who asked for a feature that is off, and what to answer (ADR-0091). */
function Requests() {
  const requests = useFeatureRequests();
  const features = new Map<string, FeatureRequest[]>();
  for (const r of requests.data ?? []) features.set(r.feature, [...(features.get(r.feature) ?? []), r]);
  return (
    <>
      {[...features.values()].map((asked) => (
        <Asked key={asked[0]!.feature} feature={asked[0]!.feature} asked={asked} />
      ))}
    </>
  );
}

function Asked({ feature, asked }: { feature: SandboxFeature; asked: FeatureRequest[] }) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.sandbox");
  const r = useTranslations("settings.sandbox.requests");
  const format = useFormatter();
  const notify = useNotify();
  const answer = useAnswerFeatureRequests();
  const openSettings = useUi((s) => s.openSettings);
  // What is set up on a screen of its own, where the service is chosen, and is not a switch here.
  const screen = SET_UP_IN[feature];
  const name =
    feature === "code" ? t("title") : isSwitch(feature) ? t(`${feature}.label`) : r(`names.${feature}`);
  const reply = (accept: boolean) =>
    answer.mutate(
      { feature, accept },
      {
        onSuccess: () => notify.saved(r(accept ? "accepted" : "declined", { feature: name })),
        onError: notify.error,
      },
    );
  return (
    <section
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      aria-label={r("title", { feature: name })}
    >
      <h4 className="m-0 text-sm font-semibold">{r("title", { feature: name })}</h4>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {asked.map((a) => (
          <li key={a.id} className="text-sm">
            <b className="font-medium">{a.user_name || r("someone")}</b>{" "}
            <span className="text-xs text-muted">
              {format.dateTime(new Date(a.created_at), { dateStyle: "medium" })}
            </span>
            {a.note && <p className="m-0 mt-0.5 break-words">{a.note}</p>}
          </li>
        ))}
      </ul>
      {screen && <p className="m-0 text-xs text-muted">{r("setUpFirst")}</p>}
      <div className="flex flex-wrap gap-2">
        {screen && (
          <Button size="compact-sm" onClick={() => openSettings(screen)}>
            {r("open")}
          </Button>
        )}
        <Explained info={tips(screen ? "feature.there" : "feature.accept")}>
          <Button
            size="compact-sm"
            variant={screen ? "default" : "filled"}
            loading={answer.isPending}
            onClick={() => reply(true)}
          >
            {r(screen ? "there" : "accept")}
          </Button>
        </Explained>
        <Button size="compact-sm" variant="default" loading={answer.isPending} onClick={() => reply(false)}>
          {r("decline")}
        </Button>
      </div>
    </section>
  );
}

/** Where the image of a feature stands while the feature is on (ADR-0045). */
function FeatureImage({
  feature,
  state,
  error,
}: {
  feature: "browser" | "app_builds" | "workshop";
  state: string;
  error?: string | null;
}) {
  const all = useTranslations("settings.sandbox");
  const t = useTranslations(`settings.sandbox.${feature}`);
  if (state === "ready") {
    return (
      <p className="m-0 ps-12 text-xs text-muted" role="status">
        {t("ready")}
      </p>
    );
  }
  if (state === "failed" || state === "no_room") {
    return (
      <Notice role="alert" className="ms-12">
        {state === "failed" ? t("failed", { error: error ?? "" }) : all("noRoom")}
      </Notice>
    );
  }
  return (
    <p className="m-0 flex items-center gap-2 ps-12 text-xs text-muted" role="status">
      <Loader size="xs" />
      {t("downloading")}
    </p>
  );
}

/** The sites programs and the browser may reach, inside what the sandbox allows (ADR-0045). */
function Sites({ sites, ceiling }: { sites: string[] | null; ceiling: string[] | null }) {
  const t = useTranslations("settings.sandbox.sites");
  const notify = useNotify();
  const save = useSetSandboxSites();
  const [only, setOnly] = useState(sites !== null);
  const [text, setText] = useState((sites ?? []).join("\n"));
  const [error, setError] = useState<string | null>(null);
  // Known only while the sandbox answers; `*` is every public site.
  const any = ceiling?.includes("*") ?? false;
  const list = text
    .split(/[\n,]/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const submit = () => {
    setError(null);
    save.mutate(only ? list : null, {
      onSuccess: () => notify.saved(),
      onError: (e) => {
        const field = e instanceof ApiError ? e.fields.find((f) => f.field === "sites") : undefined;
        if (field) saidHere(e, field.field);
        if (field?.code === "too_many") setError(t("tooMany"));
        else if (field) setError(t("invalid"));
        else notify.error(e);
      },
    });
  };
  return (
    <section className="flex flex-col gap-2 border-t border-line pt-3" aria-labelledby="sandbox-sites">
      <h3 id="sandbox-sites" className="m-0 text-sm font-semibold text-ink">
        {t("title")}
      </h3>
      <p className="m-0 text-xs text-muted">
        {t("help")}
        {ceiling && ceiling.length > 0 && !any && ` ${t("ceiling", { sites: ceiling.join(", ") })}`}
      </p>
      <SegmentedControl
        size="xs"
        className="self-start"
        value={only ? "only" : "all"}
        onChange={(v) => setOnly(v === "only")}
        data={[
          { value: "all", label: t(any ? "every" : "all") },
          { value: "only", label: t("only") },
        ]}
      />
      <p className="m-0 text-xs text-muted">{t(only ? "onlyHelp" : any ? "everyHelp" : "allHelp")}</p>
      {only && (
        <Textarea
          size="xs"
          label={t("label")}
          description={t("format")}
          placeholder={"pypi.org\n*.github.com\nnas.lan:8080"}
          autosize
          minRows={3}
          maxRows={10}
          value={text}
          error={error}
          onChange={(e) => setText(e.currentTarget.value)}
        />
      )}
      <DisabledReason className="self-start" reason={only && list.length === 0 ? t("needs") : null}>
        <Button size="xs" loading={save.isPending} disabled={only && list.length === 0} onClick={submit}>
          {t("save")}
        </Button>
      </DisabledReason>
    </section>
  );
}
