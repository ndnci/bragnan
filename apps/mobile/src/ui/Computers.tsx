/** The person's computers (ADR-0144): which ones answer, and disconnecting one at once from the phone. What
 *  each one allows is chosen on that computer. */
import { Alert } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "./failure";
import { Button, Card, Label, Note, Notice, Title } from "./kit";

type Computer = Schemas["Computer"];

export function Computers() {
  const t = useTranslations("shared.computers");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const { instance } = useApp();
  const failure = useFailure();
  const key = ["settings", instance?.id, "computers"];
  const all = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/computers")),
    // One that falls asleep says nothing: that it is not there any more is only seen by asking.
    refetchInterval: (q) => (q.state.data?.some((c) => c.there) ? 30_000 : LIVE_REREAD_MS),
  });
  const disconnect = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/auth/sessions/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  // Nothing to say to who has none: a computer is connected from the computer.
  if (!all.data?.length) return null;

  const ask = (c: Computer) =>
    Alert.alert(t("disconnect"), t("disconnectAsk", { name: c.name ?? t("unnamed") }), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("disconnect"), style: "destructive", onPress: () => disconnect.mutate(c.id) },
    ]);

  return (
    <>
      <Title>{t("title")}</Title>
      {all.data.map((c) => {
        const { folders, programs, screen, hands, agents = [], sites = [] } = c.rights;
        const state = !c.there ? "away" : c.paused ? "paused" : "there";
        return (
          <Card key={c.id}>
            <Label>{c.name ?? t("unnamed")}</Label>
            <Note tone={state === "there" ? "ok" : undefined}>{t(`state.${state}`)}</Note>
            <Note>
              {sites.length > 0
                ? t("allowsSites", { count: sites.length })
                : folders.length + programs.length + agents.length === 0 && !screen
                  ? t("nothingAllowed")
                  : t("allows", { folders: folders.length, programs: programs.length })}
            </Note>
            {agents.length > 0 && <Note>{t("allowsAgents", { count: agents.length })}</Note>}
            {screen && <Note>{t("allowsScreen")}</Note>}
            {hands && <Note>{t("allowsHands")}</Note>}
            <Button
              kind="danger"
              label={t("disconnect")}
              disabled={disconnect.isPending}
              onPress={() => ask(c)}
            />
          </Card>
        );
      })}
      <Note>{t("chosenThere")}</Note>
      {disconnect.error && <Notice tone="danger">{failure(disconnect.error)}</Notice>}
    </>
  );
}
