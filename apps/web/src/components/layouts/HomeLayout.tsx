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
import { useLayoutName } from "./names";

const LayoutsWindow = dynamic(() => import("./LayoutsWindow"));

const VIEWS: Record<Screen, string> = { wide: "layouts", phone: "layouts-phone" };
/** Where one's own are made. */
const MAKING = "layouts-make";

/** My Bragnan → Profile → Home screen: how the home screen is arranged on this account's browsers, and choosing another. */
export function HomeLayout() {
  const t = useTranslations("settings.layout");
  const nameOf = useLayoutName();
  const wide = useWideLayout().layout;
  const small = usePhoneLayout().layout;
  const onPhone = usePhone();
  const route = useUi((s) => s.route);
  const go = useUi((s) => s.go);
  // In the setup assistant the panel is not the one of the address: the window opens over it.
  const [here, setHere] = useState<Screen | null>(null);
  const inPanel = route.panel === "account" && route.section === "home";
  const view = inPanel ? route.view : undefined;
  const making = view === MAKING;
  const screen =
    here ??
    (Object.keys(VIEWS) as Screen[]).find((s) => VIEWS[s] === view) ??
    (making ? (onPhone ? "phone" : "wide") : null);
  const open = (screen: Screen, replace = false) =>
    inPanel ? go({ panel: "account", section: "home", view: VIEWS[screen] }, { replace }) : setHere(screen);
  const close = () => {
    setHere(null);
    if (inPanel) go({ panel: "account", section: "home" }, { replace: true });
  };
  const shown = [
    { screen: "wide", layout: wide, name: nameOf(wide) },
    { screen: "phone", layout: small, name: nameOf(small, true) },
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
        making={making}
        onMaking={
          inPanel
            ? (on, screen) =>
                go(
                  { panel: "account", section: "home", view: on ? MAKING : VIEWS[screen] },
                  { replace: true },
                )
            : undefined
        }
        onClose={close}
      />
    </div>
  );
}
