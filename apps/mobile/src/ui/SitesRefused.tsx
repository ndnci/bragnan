/**
 * Under an answer, the sites that refused the address of the server: the way out the person has and does not use for
 * this, or the screen where one is set up, as on the web. Nothing is turned on without their press.
 */
import { useState } from "react";
import { useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import type { RunStep } from "@bragnan/client";
import { ruleOf } from "@bragnan/client/waysOut";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "./failure";
import { Actions, Button, Card, Heading, Note, Notice } from "./kit";

/** Three at most: past that, one card more says nothing new. */
const MOST = 3;
/** What meets a site that refuses. */
const READS = ["pages", "browser"] as const;

export function SitesRefused({ steps, onRetry }: { steps: RunStep[]; onRetry?: () => void }) {
  const sites = new Set(
    steps.flatMap((s) => (s.status === "failed" && s.subject?.kind === "refused_site" ? [s.subject.id] : [])),
  );
  return [...sites].slice(0, MOST).map((site) => <SiteRefused key={site} site={site} onRetry={onRetry} />);
}

function SiteRefused({ site, onRetry }: { site: string; onRetry?: () => void }) {
  const t = useTranslations("shared.waysOut.refused");
  const router = useRouter();
  const failure = useFailure();
  const api = useApi();
  const qc = useQueryClient();
  const { instance } = useApp();
  const key = ["ways-out", instance?.id];
  const all = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/ways-out")) });
  // Theirs, and known to work: only the press is missing.
  const ready = all.data?.ways.find((w) => !w.instance && w.status === "ok");
  const [now, setNow] = useState<string>();
  const turnOn = useMutation({
    mutationFn: (w: Schemas["WayOut"]) =>
      unwrap(
        api.PATCH("/api/v1/ways-out/{id}", {
          params: { path: { id: w.id } },
          body: {
            enabled: true,
            uses: [...new Set([...w.uses, ...READS])],
            // One kept for some sites gets this one too; the others take it when a site refuses.
            ...(READS.some((u) => ruleOf(w, u) === "sites")
              ? { sites: [...new Set([...w.sites, site])] }
              : {}),
          },
        }),
      ),
    onSuccess: (_, w) => {
      setNow(w.label);
      void qc.invalidateQueries({ queryKey: key });
    },
  });
  if (all.isLoading) return null;
  return (
    <Card>
      <Heading icon="wayOut" tone="warn">
        {t("title", { site })}
      </Heading>
      <Note tone={now ? "ok" : undefined}>{now ? t("turnedOn", { name: now }) : t("about")}</Note>
      {turnOn.error && <Notice tone="danger">{failure(turnOn.error)}</Notice>}
      <Actions>
        {now ? (
          onRetry && <Button small icon="refresh" label={t("retry")} onPress={onRetry} />
        ) : ready ? (
          <Button
            small
            label={t("turnOn", { name: ready.label })}
            busy={turnOn.isPending}
            onPress={() => turnOn.mutate(ready)}
          />
        ) : (
          <Button small icon="settings" label={t("setUp")} onPress={() => router.push("/ways-out")} />
        )}
      </Actions>
    </Card>
  );
}
