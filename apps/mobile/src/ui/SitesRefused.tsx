/** Under an answer, the sites that refused the address of the server, and the screen where a way out is set up. */
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import type { RunStep } from "@bragnan/client";
import { Button, Card, Label, Note } from "./kit";

/** Three at most: past that, one card more says nothing new. */
const MOST = 3;

export function SitesRefused({ steps }: { steps: RunStep[] }) {
  const t = useTranslations("shared.waysOut.refused");
  const router = useRouter();
  const sites = new Set(
    steps.flatMap((s) => (s.status === "failed" && s.subject?.kind === "refused_site" ? [s.subject.id] : [])),
  );
  return [...sites].slice(0, MOST).map((site) => (
    <Card key={site}>
      <Label>{t("title", { site })}</Label>
      <Note>{t("about")}</Note>
      <Button label={t("setUp")} onPress={() => router.push("/ways-out")} />
    </Card>
  ));
}
