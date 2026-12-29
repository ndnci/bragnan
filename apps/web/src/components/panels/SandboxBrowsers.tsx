"use client";

import { Button, Loader, Radio, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconAlertTriangle, IconDeviceDesktop, IconInfoCircle, IconWorldSearch } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useId, useState } from "react";
import {
  type InstanceSetting,
  type SandboxBrowser,
  useInstanceSettings,
  useRemoveInstanceSetting,
  useSaveInstanceSetting,
  useTrySandboxBrowser,
} from "@/lib/api";
import type { Brand } from "@/lib/brandLogos";
import { confirmAction } from "@/lib/confirm";
import { BrandLogo } from "../BrandLogo";
import { DisabledReason, InfoBadge } from "../Explain";
import { Select } from "../Select";
import { useSizes } from "./localModels/Rating";
import { OptionForm } from "./options/OptionForm";
import { useNotify } from "./ui";

const AUTO = "auto";
/** Those this version has words for. */
const KNOWN = ["full", "light", "chrome", "text", "own"] as const;
type Known = (typeof KNOWN)[number];
const known = (id: string): id is Known => (KNOWN as readonly string[]).includes(id);

/** The program each one is, by its logo; somebody's own may be any. */
const LOGOS: Record<Exclude<Known, "own">, Brand> = {
  full: "chromium",
  light: "chromium",
  chrome: "chrome",
  text: "lightpanda",
};

function Logo({ id }: { id: Known }) {
  if (id === "own") return <IconDeviceDesktop size={18} aria-hidden="true" className="shrink-0" />;
  return <BrandLogo brand={LOGOS[id]} />;
}

/** Which browser the assistant has (ADR-0153): what each one can do, takes and lacks. */
export function SandboxBrowsers({ browsers }: { browsers: SandboxBrowser[] }) {
  const t = useTranslations("settings.sandbox.browsers");
  const names = useTranslations("options.units.browser_engine");
  const notify = useNotify();
  const save = useSaveInstanceSetting();
  const remove = useRemoveInstanceSetting();
  const title = useId();
  const settings = (useInstanceSettings().data?.groups ?? []).flatMap((g) => (g.by_host ? [] : g.settings));
  const unit = settings.find((u) => u.id === "browser_engine");
  const own = settings.find((u) => u.id === "own_browser");
  const camouflage = settings.find((u) => u.id === "browser_camouflage");
  const helpers = settings.find((u) => u.id === "helpers_browser");
  /** The address of one's own browser is being written: to use it once it is there, or only to change it. */
  const [writing, setWriting] = useState<"use" | "change" | null>(null);
  const shown = browsers.filter((b) => known(b.id));
  // A role that does not set the server, or a host that keeps this to itself.
  if (!unit || shown.length === 0) return null;
  const chosen = unit.fields[0]?.value || AUTO;
  const fits = shown.find((b) => b.recommended);

  const take = (id: string) =>
    save.mutate(
      { unit: unit.id, values: { engine: id === AUTO ? null : id } },
      { onSuccess: () => notify.saved(), onError: notify.error },
    );
  const choose = async (id: string) => {
    if (id === chosen) return;
    if (
      id === "chrome" &&
      !(await confirmAction({
        title: t("chromeTitle"),
        message: t("chromeAsk"),
        confirmLabel: t("chromeConfirm"),
        danger: false,
      }))
    )
      return;
    if (id === "own") {
      const yes = await confirmAction({
        title: t("ownTitle"),
        message: t("ownAsk"),
        confirmLabel: t("ownConfirm"),
        danger: false,
      });
      if (!yes) return;
      if (!shown.find((b) => b.id === id)?.place) return setWriting("use");
    }
    take(id);
  };
  const forget = async () => {
    const yes = await confirmAction({
      title: t("ownForgetTitle"),
      message: t("ownForgetAsk"),
      confirmLabel: t("ownForget"),
    });
    if (yes)
      remove.mutate(
        { unit: "own_browser", password: null },
        { onSuccess: () => notify.saved(), onError: notify.error },
      );
  };

  return (
    <section className="flex flex-col gap-3 ps-0 sm:ps-12" aria-labelledby={title}>
      <div>
        <h4 id={title} className="m-0 text-sm font-semibold">
          {names("name")}
        </h4>
        <p className="m-0 mt-0.5 text-xs text-muted">{t("intro")}</p>
      </div>
      <Radio.Group value={chosen} onChange={(id) => void choose(id)} aria-labelledby={title}>
        <div className="flex flex-col gap-2">
          <div className="rounded-xl border border-line px-3 py-2">
            <Radio
              value={AUTO}
              disabled={save.isPending}
              label={names("engine_auto")}
              description={fits ? t("autoNow", { name: names(`engine_${fits.id as Known}`) }) : undefined}
            />
          </div>
          {KNOWN.map((id) => {
            const b = shown.find((x) => x.id === id);
            return (
              b && (
                <Choice
                  key={id}
                  browser={b}
                  busy={save.isPending}
                  onAddress={
                    b.place && own?.source === "app"
                      ? (to) => (to === "change" ? setWriting(to) : void forget())
                      : undefined
                  }
                />
              )
            );
          })}
        </div>
      </Radio.Group>
      <OptionForm
        setting={writing ? (own ?? null) : null}
        onSaved={() => writing === "use" && take("own")}
        onClose={() => setWriting(null)}
      />
      {helpers && <Helpers setting={helpers} browsers={shown} />}
      {camouflage && <Camouflage setting={camouflage} used={shown.find((b) => b.used)} />}
      <Try ready={shown.some((b) => b.used && b.image.state === "ready")} />
    </section>
  );
}

function Choice({
  browser: b,
  busy,
  onAddress,
}: {
  browser: SandboxBrowser;
  busy: boolean;
  /** Somebody's own browser has an address, which can be changed here, and forgotten when it is not used. */
  onAddress?: (to: "change" | "forget") => void;
}) {
  const t = useTranslations("settings.sandbox.browsers");
  const names = useTranslations("options.units.browser_engine");
  const { bytes } = useSizes();
  const id = b.id as Known;
  return (
    <div
      className={`flex flex-col gap-2 rounded-xl border px-3 py-2 ${b.used ? "border-accent" : "border-line"}`}
      data-testid={`browser-${b.id}`}
    >
      {/* Reversed, the end of the line is its top. */}
      <div className="flex flex-wrap-reverse items-end justify-between gap-x-3 gap-y-1">
        <Radio
          className="min-w-0 flex-[1_1_260px]"
          value={b.id}
          disabled={busy}
          label={
            <span className="flex items-center gap-2">
              <Logo id={id} />
              {names(`engine_${id}`)}
            </span>
          }
          description={t(`about.${id}`)}
        />
        <div className="flex flex-wrap items-center gap-2">
          {b.recommended && (
            <InfoBadge info={t("recommendedInfo")} size="sm" color="accent">
              {t("recommended")}
            </InfoBadge>
          )}
          {b.used && (
            <InfoBadge info={t("usedInfo")} size="sm" color="accent" variant="outline">
              {t("used")}
            </InfoBadge>
          )}
          {b.helpers && (
            <InfoBadge info={t("helpersInfo")} size="sm" color="gray" variant="outline">
              {t("helpers")}
            </InfoBadge>
          )}
        </div>
      </div>
      <p className="m-0 ps-8 text-xs text-muted">
        {[
          b.place ?? b.browser,
          t("memory", { memory: bytes(b.memory_mb * 2 ** 20) }),
          t("disk", { disk: bytes(b.disk_mb * 2 ** 20) }),
        ].join(" · ")}
      </p>
      {onAddress && (
        <div className="flex flex-wrap gap-2 ps-8">
          <Button size="compact-sm" variant="default" onClick={() => onAddress("change")}>
            {t("ownAddress")}
          </Button>
          {!b.used && (
            <Button size="compact-sm" variant="subtle" color="red" onClick={() => onAddress("forget")}>
              {t("ownForget")}
            </Button>
          )}
        </div>
      )}
      {(b.used || b.helpers) && b.image.state === "downloading" && (
        <p className="m-0 flex items-center gap-2 ps-8 text-xs text-muted" role="status">
          <Loader size="xs" />
          {t(b.made_here ? "making" : "downloading")}
        </p>
      )}
    </div>
  );
}

const HELPERS = ["text", "light", "same"] as const;

/** The browser of the helpers of a request (ADR-0161): several work side by side, so theirs takes less. */
function Helpers({ setting, browsers }: { setting: InstanceSetting; browsers: SandboxBrowser[] }) {
  const t = useTranslations("settings.sandbox.browsers");
  const names = useTranslations("options.units.helpers_browser");
  const { bytes } = useSizes();
  const notify = useNotify();
  const save = useSaveInstanceSetting();
  const own = browsers.some((b) => b.id === "own" && b.used);
  const takes = (id: string) => {
    const b = browsers.find((x) => x.id === id);
    return b && t("memory", { memory: bytes(b.memory_mb * 2 ** 20) });
  };
  return (
    <DisabledReason className="max-w-xl" reason={own ? t("helpersOwn") : null}>
      <Select
        label={names("name")}
        description={names("about")}
        value={own ? "same" : setting.fields[0]?.value || "text"}
        disabled={own || save.isPending}
        allowDeselect={false}
        data={HELPERS.map((id) => ({
          value: id,
          label: names(`engine_${id}`),
          hint: [id === "text" && t("recommended"), id === "same" ? t("helpersSame") : takes(id)]
            .filter(Boolean)
            .join(" · "),
          icon:
            id === "same" ? (
              <IconWorldSearch size={18} aria-hidden="true" />
            ) : (
              <BrandLogo brand={LOGOS[id]} />
            ),
        }))}
        onChange={(engine) =>
          save.mutate(
            { unit: setting.id, values: { engine } },
            { onSuccess: () => notify.saved(), onError: notify.error },
          )
        }
      />
    </DisabledReason>
  );
}

/** Whether the browser hides from sites that a program drives it (ADR-0155), and what that puts at stake. */
function Camouflage({ setting, used }: { setting: InstanceSetting; used?: SandboxBrowser }) {
  const t = useTranslations("settings.sandbox.browsers");
  const names = useTranslations("options.units.browser_camouflage");
  const notify = useNotify();
  const save = useSaveInstanceSetting();
  const on = setting.fields[0]?.value === "true";
  const able = used?.camouflage ?? false;
  const change = async (to: boolean) => {
    if (
      to &&
      !(await confirmAction({
        title: t("camouflageTitle"),
        message: t("camouflageAsk"),
        confirmLabel: t("camouflageConfirm"),
        danger: false,
      }))
    )
      return;
    save.mutate(
      { unit: setting.id, values: { enabled: String(to) } },
      { onSuccess: () => notify.saved(), onError: notify.error },
    );
  };
  return (
    <div className="flex flex-col gap-2">
      <DisabledReason className="self-start" reason={able || on ? null : t("camouflageUnable")}>
        <Switch
          checked={on}
          disabled={save.isPending || !(able || on)}
          label={names("name")}
          description={t("camouflageHint")}
          onChange={(e) => void change(e.currentTarget.checked)}
        />
      </DisabledReason>
      {on && (
        <Alert
          variant="light"
          color={able ? "yellow" : "gray"}
          icon={
            able ? (
              <IconAlertTriangle size={16} aria-hidden="true" />
            ) : (
              <IconInfoCircle size={16} aria-hidden="true" />
            )
          }
        >
          {t(able ? "camouflageOn" : "camouflageUnable")}
        </Alert>
      )}
    </div>
  );
}

/** Starts the browser in use, and shows what a site sees of it. */
function Try({ ready }: { ready: boolean }) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.sandbox.browsers");
  const format = useFormatter();
  const notify = useNotify();
  const attempt = useTrySandboxBrowser();
  const seen = attempt.data;
  const facts = seen
    ? [
        [t("seen.browser"), `${seen.name} ${seen.version}`],
        [t("seen.userAgent"), seen.user_agent],
        [t("seen.language"), seen.language],
        [t("seen.timeZone"), seen.time_zone],
        [t("seen.automated"), t(seen.automated ? "seen.yes" : "seen.no")],
        [
          t("seen.started"),
          format.number((seen.started_ms ?? 0) / 1000, {
            style: "unit",
            unit: "second",
            maximumFractionDigits: 1,
          }),
        ],
      ]
    : [];
  return (
    <div className="flex flex-col gap-2">
      <DisabledReason info={tips("tryBrowser")} className="self-start" reason={ready ? null : t("tryLater")}>
        <Button
          size="compact-sm"
          variant="default"
          loading={attempt.isPending}
          disabled={!ready}
          onClick={() => attempt.mutate(undefined, { onError: notify.error })}
        >
          {t("try")}
        </Button>
      </DisabledReason>
      {seen && (
        <dl
          className="m-0 grid grid-cols-1 gap-x-4 gap-y-1 rounded-xl border border-line px-3 py-2 text-xs sm:grid-cols-[max-content_1fr]"
          aria-label={t("seen.title")}
        >
          {facts.map(([what, value]) => (
            <div key={what} className="contents">
              <dt className="text-muted">{what}</dt>
              <dd className="m-0 min-w-0 break-words">
                <bdi>{value}</bdi>
              </dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}

/** The image was named on the server: it is the only browser there is. */
export function OwnBrowserImage() {
  const t = useTranslations("settings.sandbox.browsers");
  return (
    <Alert className="sm:ms-12" variant="light" color="gray">
      {t("ownImage")}
    </Alert>
  );
}
