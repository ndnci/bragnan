/** Bringing what another assistant knows: an archive of the phone, what comes of it, and how far it is. */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { Alert, Linking, ScrollView, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { accepts } from "@bragnan/client/accepts";
import { ARCHIVES } from "@bragnan/client/imports";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { forget, uploadImport, type PhoneFile } from "@/attach";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { GiveSheet } from "@/ui/files/Choose";
import { After } from "@/ui/importing/After";
import { BetterAfter } from "@/ui/importing/Better";
import { Before, type Asked } from "@/ui/importing/Before";
import { LookedAt } from "@/ui/importing/LookedAt";
import { UndoButton, Undone } from "@/ui/importing/Undo";
import { Actions, Button, Label, Note, Notice, Row, Screen, Title } from "@/ui/kit";
import { Tag } from "@/ui/answer/parts";
import { SkeletonRows } from "@/ui/Skeleton";

type Item = Schemas["AgentImport"];
type Part = Schemas["AgentImportPart"];

const NOT_READ = { documents: false, files: false, conversations: 0 };

export default function Import() {
  const t = useTranslations("shared.imports");
  const tm = useTranslations("imports");
  const tc = useTranslations("common");
  const format = useFormatter();
  const failure = useFailure();
  const api = useApi();
  const { instance, session } = useApp();
  const qc = useQueryClient();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const offered = me.data?.features?.includes("import_assistant") ?? false;
  const [shown, setShown] = useState<string>();
  const [said, setSaid] = useState<string>();
  const [giving, setGiving] = useState(false);
  /** How much of the archive is sent. */
  const [sent, setSent] = useState<number>();
  /** The import that is shown is above the list it is chosen in: choosing one goes up to it. */
  const screen = useRef<ComponentRef<typeof ScrollView>>(null);
  const top = useRef(0);
  const show = (id: string) => {
    setShown(id);
    screen.current?.scrollTo({ y: top.current, animated: true });
  };
  const key = ["imports", instance?.id];
  const fail = (e: unknown) =>
    setSaid(failure(e, e instanceof ApiError && e.status === 422 ? tm("notRead") : undefined));
  const refresh = () => qc.invalidateQueries({ queryKey: key });

  const all = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/imports")),
    refetchInterval: ({ state: { data } }) =>
      data?.some((i) => i.status === "running" || i.status === "undoing")
        ? 1500
        : data?.some((i) => i.digest.status === "running" || i.busy)
          ? 5000
          : false,
  });
  const upload = useMutation({
    mutationFn: async (bring: () => Promise<PhoneFile[]>) => {
      const picked = await bring();
      const file = picked[0];
      if (!file || !session) return null;
      setSent(0);
      try {
        return await uploadImport(session, file, setSent);
      } finally {
        forget(picked);
      }
    },
    onMutate: () => setSaid(undefined),
    onSuccess: (item) => {
      if (item) {
        show(item.id);
        // Bragnan looks at it while the person does.
        if (offered) ask.mutate({ item });
      }
      return refresh();
    },
    onError: fail,
    onSettled: () => setSent(undefined),
  });
  const words = (item: Pick<Item, "platform">, stage: "before" | "after") =>
    t(`look.${stage}.ask`, { platform: t(`platforms.${item.platform}`) });
  const ask = useMutation({
    mutationFn: ({ item, text, proposals = [] }: { item: Item; text?: string; proposals?: string[] }) =>
      unwrap(
        api.POST("/api/v1/imports/{id}/ask", {
          params: { path: { id: item.id } },
          body: { text: text ?? words(item, item.status === "done" ? "after" : "before"), proposals },
        }),
      ),
    onMutate: () => setSaid(undefined),
    onSuccess: refresh,
    onError: fail,
  });
  const run = useMutation({
    mutationFn: ({ id, asked }: { id: string; asked: Asked }) =>
      unwrap(api.POST("/api/v1/imports/{id}/run", { params: { path: { id } }, body: asked })),
    onMutate: () => setSaid(undefined),
    onSuccess: refresh,
    onError: fail,
  });
  const cancel = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/imports/{id}", { params: { path: { id } } })),
    onSuccess: refresh,
    onError: fail,
  });

  const undo = useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/imports/{id}/undo", { params: { path: { id } } })),
    onMutate: () => setSaid(undefined),
    onSuccess: refresh,
    onError: fail,
  });

  const items = all.data ?? [];
  const now = items.find((i) => i.id === shown) ?? items[0];
  // What every other screen shows of it is gone.
  const undoing = now?.status === "undoing";
  const was = useRef(undoing);
  useEffect(() => {
    if (was.current && !undoing) void qc.invalidateQueries();
    was.current = undoing;
  }, [undoing, qc]);
  const again = (item: Item) =>
    run.mutate({
      id: item.id,
      asked: {
        secrets: item.asked?.secrets ?? [],
        digest: item.asked?.digest ?? NOT_READ,
        skip: item.asked?.skip ?? [],
        folder: item.asked?.folder,
        then: item.asked?.then,
        proposals: item.asked?.proposals ?? [],
      },
    });
  /** One of the things left aside. A reading that was stopped stays so. */
  const also = (item: Item, part: Part) =>
    run.mutate({
      id: item.id,
      asked: {
        secrets: item.asked?.secrets ?? [],
        digest: item.digest.status === "cancelled" ? NOT_READ : (item.asked?.digest ?? NOT_READ),
        skip: (item.report?.left_out ?? []).map((l) => l.part).filter((p) => p !== part),
        folder: item.asked?.folder,
        then: item.asked?.then,
        proposals: item.asked?.proposals ?? [],
      },
    });

  return (
    <Screen scroller={screen}>
      <Stack.Screen options={{ title: t("tab") }} />
      <Note>{t("intro")}</Note>
      <Note>{t("sources")}</Note>
      <Actions>
        <Button icon="attach" label={t("choose")} busy={upload.isPending} onPress={() => setGiving(true)} />
        <Button
          kind="neutral"
          label={tm("server")}
          onPress={() => void Linking.openURL(`${instance?.url}/account/import/ssh`).catch(() => undefined)}
        />
      </Actions>
      <GiveSheet
        open={giving}
        title={t("choose")}
        fits={(mime, name) => accepts(ARCHIVES, mime, name)}
        onClose={() => setGiving(false)}
        onGive={(bring) => upload.mutate(bring)}
      />
      {sent !== undefined && (
        <Note>
          {sent < 1
            ? `${t("uploading")} · ${format.number(sent, { style: "percent", maximumFractionDigits: 0 })}`
            : t("reading")}
        </Note>
      )}
      {said && <Notice tone="danger">{said}</Notice>}
      {all.isLoading && <SkeletonRows />}

      {now && now.status !== "cancelled" && (
        <View style={{ gap: 12 }} onLayout={(e) => (top.current = e.nativeEvent.layout.y)}>
          {(now.status === "previewed" || now.status === "done") && (
            <LookedAt
              item={now}
              offered={offered}
              asking={ask.isPending}
              onAsk={() => ask.mutate({ item: now })}
            />
          )}
          {now.status === "done" && (
            <BetterAfter
              key={`better-${now.id}`}
              item={now}
              offered={offered}
              asking={ask.isPending}
              onAsk={(text, proposals) => ask.mutate({ item: now, text, proposals })}
            />
          )}
          {now?.status === "previewed" && (
            <Before
              key={now.id}
              item={now}
              starting={run.isPending}
              cancelling={cancel.isPending}
              finishes={offered ? words(now, "after") : null}
              onStart={(asked) => run.mutate({ id: now.id, asked })}
              onCancel={() =>
                Alert.alert(t("cancelling.title"), t("cancelling.what"), [
                  { text: tc("back"), style: "cancel" },
                  { text: t("cancelling.do"), style: "destructive", onPress: () => cancel.mutate(now.id) },
                ])
              }
            />
          )}
          {now && ["running", "failed", "done"].includes(now.status) && (
            <After
              item={now}
              starting={run.isPending}
              onRetry={() => again(now)}
              onAlso={(part) => also(now, part)}
            />
          )}
        </View>
      )}
      {now && (now.status === "done" || now.status === "failed") && (
        <UndoButton item={now} busy={undo.isPending} onUndo={() => undo.mutate(now.id)} />
      )}
      {now && (now.status === "undoing" || now.status === "undone") && (
        <Undone item={now} starting={run.isPending} onAgain={() => again(now)} />
      )}

      {items.length > 1 && (
        <>
          <Title>{t("history")}</Title>
          {items.map((i) => {
            const name = t(`platforms.${i.platform}`);
            const when = format.dateTime(new Date(i.created_at), { dateStyle: "medium", timeStyle: "short" });
            const state = t(`status.${i.status}`);
            const other = i.id !== now?.id && i.status !== "cancelled";
            return (
              <Row
                key={i.id}
                accessibilityLabel={[name, state, when].join(", ")}
                onPress={other ? () => show(i.id) : undefined}
              >
                <View style={{ flex: 1, gap: 2 }}>
                  <Label>{name}</Label>
                  <Note>{when}</Note>
                </View>
                <Tag tone={i.status === "done" ? "good" : i.status === "failed" ? "danger" : "neutral"}>
                  {state}
                </Tag>
              </Row>
            );
          })}
        </>
      )}
    </Screen>
  );
}
