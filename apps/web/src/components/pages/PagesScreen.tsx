"use client";

import "./pages.css";
import { useUi } from "@/lib/store";
import { useOffered } from "@/lib/access";
import { useTranslations } from "next-intl";
import { Button } from "@mantine/core";
import { Explained } from "../Explain";
import { Overview } from "./Overview";
import { PageScreen } from "./PageScreen";

/** The other side of the home screen (ADR-0260): every page of the person, or one of them. */
export function PagesScreen({ open }: { open: string | null }) {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const offered = useOffered("pages");
  const turn = useUi((s) => s.turn);
  return (
    <main className="pages-screen">
      {!offered ? (
        <div className="flex flex-col items-center gap-3 pt-[20dvh] text-center">
          <h1 className="m-0 text-xl font-medium">{t("title")}</h1>
          <p className="m-0 text-sm text-muted">{t("off")}</p>
          <Explained info={tips("back")}>
            <Button variant="default" onClick={turn}>
              {t("home")}
            </Button>
          </Explained>
        </div>
      ) : open ? (
        <PageScreen key={open} id={open} />
      ) : (
        <Overview />
      )}
    </main>
  );
}
