/** Ways out to the internet (ADR-0137): the address sites see instead of the server's, as on the web. */
import { useState } from "react";
import { Alert, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ownChoices } from "@bragnan/client/waysOut";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Button, Card, Label, Note, Notice, Row, Screen, Title, Toggle } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { CheckResult, useSeen, useWhy } from "@/ui/waysOut/CheckResult";
import { WayOutForm } from "@/ui/waysOut/WayOutForm";

type WayOut = Schemas["WayOut"];
type Open = { at: "form"; way?: WayOut } | { at: "check"; way: WayOut };

export default function WaysOut() {
  const t = useTranslations("shared.waysOut");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const failure = useFailure();
  const { instance } = useApp();
  const [open, setOpen] = useState<Open>();
  const [said, setSaid] = useState<string>();
  const key = ["ways-out", instance?.id];
  const all = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/ways-out")) });
  const settled = {
    onMutate: () => setSaid(undefined),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
    onError: (e: unknown) => setSaid(failure(e)),
  };
  const turn = useMutation({
    mutationFn: (w: { id: string; enabled: boolean }) =>
      unwrap(
        api.PATCH("/api/v1/ways-out/{id}", {
          params: { path: { id: w.id } },
          body: { enabled: w.enabled },
        }),
      ),
    ...settled,
  });
  const remove = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/ways-out/{id}", { params: { path: { id } } })),
    ...settled,
  });
  const check = useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/ways-out/{id}/check", { params: { path: { id } } })),
    onSuccess: settled.onSuccess,
  });
  const verify = (way: WayOut) => {
    void settled.onSuccess();
    setOpen({ at: "check", way });
    check.mutate(way.id);
  };
  const mine = all.data?.ways.filter((w) => !w.instance) ?? [];
  const given = all.data?.ways.filter((w) => w.instance && w.enabled) ?? [];

  if (open)
    return (
      <Screen key={open.at}>
        <Stack.Screen options={{ title: open.way?.label ?? t("add") }} />
        {open.at === "form" ? (
          <WayOutForm
            way={open.way}
            tunnels={!!all.data?.tunnels}
            onCancel={() => setOpen(undefined)}
            onSaved={verify}
          />
        ) : (
          <CheckResult
            name={open.way.label}
            way={check.data?.way}
            devices={check.data?.devices ?? []}
            pending={check.isPending}
            error={check.error}
            onAgain={() => verify(open.way)}
            onEdit={() => setOpen({ at: "form", way: check.data?.way ?? open.way })}
            onClose={() => setOpen(undefined)}
          />
        )}
      </Screen>
    );
  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      <Note>{t("intro")}</Note>
      {all.isLoading && <SkeletonRows />}
      {all.error && (
        <>
          <Notice tone="danger">{failure(all.error)}</Notice>
          <Button kind="plain" label={tc("retry")} onPress={() => void all.refetch()} />
        </>
      )}
      {all.data && mine.length === 0 && (
        <Card>
          <Label>{t("start")}</Label>
          <Note>{t("startHint")}</Note>
        </Card>
      )}
      {said && <Notice tone="danger">{said}</Notice>}
      {mine.map((w) => (
        <Card key={w.id}>
          <Shown way={w} />
          <Row>
            <View style={{ flex: 1 }}>
              <Label muted>{t("enabled", { name: w.label })}</Label>
            </View>
            <Toggle
              label={t("enabled", { name: w.label })}
              value={w.enabled}
              disabled={turn.isPending}
              onChange={(enabled) => turn.mutate({ id: w.id, enabled })}
            />
          </Row>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
            <Button small kind="plain" label={t("edit")} onPress={() => setOpen({ at: "form", way: w })} />
            <Button small kind="plain" label={t("check")} onPress={() => verify(w)} />
            <Button
              small
              kind="danger"
              label={t("remove", { name: w.label })}
              busy={remove.isPending && remove.variables === w.id}
              onPress={() =>
                Alert.alert(w.label, t("removeConfirm", { name: w.label }), [
                  { text: tc("cancel"), style: "cancel" },
                  {
                    text: t("remove", { name: w.label }),
                    style: "destructive",
                    onPress: () => remove.mutate(w.id),
                  },
                ])
              }
            />
          </View>
        </Card>
      ))}
      {mine.length > 1 && <Note>{t("order")}</Note>}
      {all.data && <Button label={t("add")} onPress={() => setOpen({ at: "form" })} />}
      {given.length > 0 && (
        <>
          <Title>{t("fromInstance")}</Title>
          <Note>{t("fromInstanceIntro")}</Note>
          {given.map((w) => (
            <Card key={w.id}>
              <Shown way={w} />
            </Card>
          ))}
        </>
      )}
    </Screen>
  );
}

/** Its name, how it is, and what goes through it. */
function Shown({ way: w }: { way: WayOut }) {
  const t = useTranslations("shared.waysOut");
  const why = useWhy();
  const seen = useSeen();
  const works = w.status === "ok";
  return (
    <>
      <Label>{w.label}</Label>
      {!w.enabled || works || w.status === "unchecked" ? (
        <Note tone={w.enabled && works ? "ok" : undefined}>
          {!w.enabled ? t("status.off") : works ? seen(w) : why(w.status)}
        </Note>
      ) : (
        <Notice>{why(w.status)}</Notice>
      )}
      <Note>
        {[
          ...w.uses.map((u) => t(`use.${u}`)),
          ownChoices(w)
            ? t("ownShort")
            : w.rule === "sites"
              ? t("sitesShort", { count: w.sites.length })
              : t(`rules.${w.rule}`),
        ].join(" · ")}
      </Note>
    </>
  );
}
