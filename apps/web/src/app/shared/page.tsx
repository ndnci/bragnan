"use client";

import { ApiError, unwrap } from "@bragnan/sdk";
import { Loader } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useSyncExternalStore } from "react";
import { AuthShell } from "@/components/AuthShell";
import { Brand } from "@/components/BrandMark";
import { GuestLanguage } from "@/components/LanguageSelect";
import { Markdown } from "@/components/Markdown";
import { AnswerValues } from "@/components/answer/context";
import { Outside } from "@/components/answer/outside";
import { api } from "@/lib/api";
import { errorMessage } from "@/lib/errors";

const onHash = (changed: () => void) => {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
};

/** What a link shows to someone without an account (ADR-0158): a copy of an answer, or of a whole conversation. */
export default function SharedPage() {
  const t = useTranslations();
  const format = useFormatter();
  // After `#`: the browser never sends it. It stays there, so that the page can be loaded again and kept.
  const token = useSyncExternalStore(
    onHash,
    () => window.location.hash.slice(1),
    () => null,
  );
  const shared = useQuery({
    queryKey: ["shared-answer", token],
    enabled: !!token,
    retry: false,
    // Each reading counts as an opening.
    staleTime: Infinity,
    queryFn: () => unwrap(api.POST("/api/v1/shared/answer", { body: { token: token! } })),
  });
  const title = shared.data?.title;
  useEffect(() => {
    if (title) document.title = `${title} · Bragnan`;
  }, [title]);

  if (token === "" || shared.isError) {
    const gone = !shared.error || (shared.error instanceof ApiError && shared.error.status === 404);
    return (
      <AuthShell title={t("shared.title")} subtitle={gone ? t("shared.gone") : errorMessage(shared.error, t)}>
        {null}
      </AuthShell>
    );
  }
  const s = shared.data;
  if (!s)
    return (
      <main className="grid min-h-dvh place-items-center">
        <Loader size="sm" aria-label={t("shared.title")} />
      </main>
    );
  const day = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "long" });
  return (
    <Outside.Provider value={true}>
      <div className="mx-auto flex min-h-dvh w-full max-w-[860px] flex-col gap-6 px-4 py-6 sm:px-6">
        <header className="flex items-center justify-between gap-3">
          <Brand />
          <GuestLanguage />
        </header>
        <main className="flex flex-1 flex-col gap-8">
          <div>
            <h1 className="m-0 text-2xl font-medium tracking-[-0.6px] [overflow-wrap:anywhere]" dir="auto">
              {s.title}
            </h1>
            <p className="m-0 mt-1 text-sm text-muted">
              {t("shared.when", { created: day(s.created_at), expires: day(s.expires_at) })}
            </p>
          </div>
          <ol className="m-0 flex list-none flex-col gap-10 p-0">
            {s.exchanges.map((e, i) => (
              <li key={i} className="flex min-w-0 flex-col gap-4">
                <div className="asked">
                  <div className="asked-words">
                    <div className="answer-asked">
                      <p className="m-0" dir="auto">
                        {e.question}
                      </p>
                    </div>
                  </div>
                </div>
                <AnswerValues id="" asking={false} written>
                  <Markdown views source={e.answer} className="answer-text" />
                </AnswerValues>
              </li>
            ))}
          </ol>
        </main>
        <footer className="border-t border-line pt-4 text-xs text-muted">{t("shared.note")}</footer>
      </div>
    </Outside.Provider>
  );
}
