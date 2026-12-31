"use client";

import { unwrap } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useParams } from "next/navigation";
import { Brand } from "@/components/BrandMark";
import { GuestLanguage } from "@/components/LanguageSelect";
import { Markdown } from "@/components/Markdown";
import { PublicDoor } from "@/components/PublicDoor";
import { AnswerValues } from "@/components/answer/context";
import { Outside } from "@/components/answer/outside";
import { api } from "@/lib/api";
import type { Schemas } from "@bragnan/sdk";

/** The page of an app on the web, for people without an account (ADR-0202). */
export function PublicApp() {
  const { slug } = useParams<{ slug: string }>();
  return (
    <PublicDoor
      slug={slug}
      what="public-app"
      open={async (body) => (await unwrap(api.POST("/api/v1/shared/app", { body }))).page}
      titleOf={(page) => page.title}
    >
      {(page) => <Opened shown={page} />}
    </PublicDoor>
  );
}

function Opened({ shown }: { shown: NonNullable<Schemas["OpenedPublicApp"]["page"]> }) {
  const t = useTranslations();
  const format = useFormatter();
  const at = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "long", timeStyle: "short" });
  return (
    <Outside.Provider value={true}>
      <div className="mx-auto flex min-h-dvh w-full max-w-[860px] flex-col gap-6 px-4 py-6 sm:px-6">
        <header className="flex items-center justify-between gap-3">
          <h1 className="m-0 text-2xl font-medium tracking-[-0.6px] [overflow-wrap:anywhere]" dir="auto">
            {shown.title}
          </h1>
          <GuestLanguage />
        </header>
        <main className="flex-1">
          <article className="app-page">
            <AnswerValues id="" asking={false} written>
              <Markdown views source={shown.markdown} className="answer-text" />
            </AnswerValues>
          </article>
        </main>
        <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-line pt-4 text-xs text-muted">
          <span>
            {shown.read_at
              ? t("publicApp.read", { at: at(shown.read_at) })
              : t("publicApp.updated", { at: at(shown.updated_at) })}{" "}
            {t("publicApp.note")}
          </span>
          <Brand />
        </footer>
      </div>
    </Outside.Provider>
  );
}
