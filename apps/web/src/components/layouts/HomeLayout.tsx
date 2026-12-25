"use client";

import { Button } from "@mantine/core";
import dynamic from "next/dynamic";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { usePhoneLayout, useWideLayout } from "@/lib/preferences";
import { usePhone } from "@/lib/screen";
import { useUi } from "@/lib/store";
import { LayoutPicture } from "./LayoutPicture";
import type { Screen } from "./LayoutsWindow";

const LayoutsWindow = dynamic(() => import("./LayoutsWindow"));

const VIEWS: Record<Screen, string> = { wide: "layouts", phone: "layouts-phone" };

/** My Bragnan → Profile: how the home screen is arranged on this account's browsers, and choosing another. */
export function HomeLayout() {
  const t = useTranslations("settings.layout");
  const wide = useWideLayout().layout;
  const small = usePhoneLayout().layout;
  const onPhone = usePhone();
  const route = useUi((s) => s.route);
  const go = useUi((s) => s.go);
  // In the setup assistant the panel is not the one of the address: the window opens over it.
  const [here, setHere] = useState<Screen | null>(null);
  const inPanel = route.panel === "account" && route.section === "general";
  const screen =
    here ??
    (inPanel ? ((Object.keys(VIEWS) as Screen[]).find((s) => VIEWS[s] === route.view) ?? null) : null);
  const open = (screen: Screen, replace = false) =>
    inPanel
      ? go({ panel: "account", section: "general", view: VIEWS[screen] }, { replace })
      : setHere(screen);
  const close = () => {
    setHere(null);
    if (inPanel) go({ panel: "account", section: "general" }, { replace: true });
  };
  const shown = [
    { screen: "wide", layout: wide, name: t(`names.${wide.id}`) },
    { screen: "phone", layout: small, name: t(`phone.names.${small.id}`) },
  ] as const;
  return (
    <div className="mb-4 flex flex-col gap-2.5" data-testid="home-layout">
      <div>
        <h4 className="m-0 text-sm font-medium">{t("label")}</h4>
        <p className="m-0 text-xs text-muted">{t("about")}</p>
      </div>
      <dl className="m-0 flex flex-wrap items-end gap-x-4 gap-y-3">
        {shown.map(({ screen, layout, name }) => (
          <div key={screen} className="flex min-w-0 items-end gap-2.5" data-screen={screen}>
            <div className="flex w-24 shrink-0 justify-center">
              <div className={screen === "phone" ? "w-9" : "w-full"}>
                <LayoutPicture layout={layout} phone={screen === "phone"} />
              </div>
            </div>
            <div className="min-w-0">
              <dt className="text-xs text-muted">{t(`screens.${screen}`)}</dt>
              <dd className="m-0 text-[13px] font-medium">{name}</dd>
            </div>
          </div>
        ))}
      </dl>
      <Button
        size="xs"
        variant="default"
        className="self-start"
        onClick={() => open(onPhone ? "phone" : "wide")}
      >
        {t("change")}
      </Button>
      <LayoutsWindow
        opened={screen !== null}
        screen={screen ?? (onPhone ? "phone" : "wide")}
        onScreen={(s) => open(s, true)}
        onClose={close}
      />
    </div>
  );
}
