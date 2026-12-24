/**
 * Views that read an API the person connected, and buttons that send to one (ADR-0138), on the phone:
 * the same rules as the web, from `@bragnan/client/live`.
 */
import { createContext, useContext, useMemo, useState, type ReactNode } from "react";
import { ActivityIndicator, Alert, Linking, Pressable, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import {
  EVERY_CHOICES,
  followed,
  inUnits,
  KEEP_CHOICES,
  liveProblem,
  nextReading,
  repairedBy,
  withOwn,
  type Followed,
  type LiveProblem,
} from "@bragnan/client/live";
import { viewOf, type FormValue, type View as AnswerView, type ViewName } from "@bragnan/client/views";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useInFront } from "@/board";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { Button } from "../kit";
import { Pick } from "../Pick";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { useAnswer } from "./context";
import { Frame, FrameActions, Small } from "./parts";
import { Text } from "@/ui/Text";

/** The view around, as the answer holds it: the server finds there what a button sends. */
export const WrittenAs = createContext<{ name: string; body: string; readAt: string | null } | null>(null);

const at = (id: string) => ({ params: { path: { id } } });

function useLive(run: string, name: string, body: string, enabled: boolean) {
  const api = useApi();
  const qc = useQueryClient();
  const front = useInFront();
  const queryKey = ["live", run, name, body];
  const read = async (why: Schemas["LiveWhy"], approve = false) => {
    const now = await unwrap(
      api.POST("/api/v1/runs/{id}/live", { ...at(run), body: { name, body, why, approve } }),
    );
    return followed(now, why === "pressed" ? undefined : qc.getQueryData<Followed>(queryKey));
  };
  const query = useQuery({
    queryKey,
    queryFn: () => read(qc.getQueryData(queryKey) ? "again" : "opened"),
    enabled,
    retry: false,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    refetchInterval: (q) => front && !q.state.error && nextReading(q.state.data),
  });
  const again = useMutation({
    mutationFn: (approve: boolean) => read("pressed", approve),
    onSuccess: (now) => qc.setQueryData(queryKey, now),
  });
  const settle = useMutation({
    mutationFn: (times: { keep: number; every: number }) =>
      unwrap(api.PUT("/api/v1/runs/{id}/live", { ...at(run), body: { name, body, ...times } })),
    onSuccess: (_, times) =>
      qc.setQueryData<Followed>(queryKey, (now) => now && { ...now, ...times, failures: 0 }),
  });
  return { query, again, settle };
}

/** A view whose data comes from an API: where from, how old it is, and how it is kept up to date. */
export function LiveView({
  name,
  body,
  title,
  api: slug,
  instead,
  children,
}: {
  name: ViewName;
  body: string;
  title?: string;
  api: string;
  instead: ReactNode;
  /** Draws the view once it has its data. */
  children: (view: AnswerView) => ReactNode;
}) {
  const t = useTranslations("views.live");
  const theme = useTheme();
  const format = useFormatter();
  const failure = useFailure();
  const { id, written } = useAnswer();
  const { demo } = useApp();
  const { query, again, settle } = useLive(id, name, body, !!id && written && !demo);
  const [open, setOpen] = useState(false);
  const now = query.data;
  const view = useMemo(() => (now?.data ? viewOf(name, now.data) : null), [name, now?.data]);
  const here = useMemo(() => ({ name, body, readAt: now?.read_at ?? null }), [name, body, now?.read_at]);
  if (!id || demo || query.isError) return instead;
  if (!now || (now.state === "reading" && !view))
    return (
      <Frame title={title}>
        <ActivityIndicator color={theme.accent} />
      </Frame>
    );
  const api = now.api?.name ?? slug;
  const problem = liveProblem(now.problem) ?? (now.data && !view ? "misfit" : null);
  const failed = (e: unknown) => Alert.alert(failure(e));
  const refresh = (approve = false) => again.mutate(approve, { onError: failed });
  const change = (times: { keep: number; every: number }) => settle.mutate(times, { onError: failed });
  const actions =
    now.state === "ask" ? null : (
      <>
        {again.isPending ? (
          <View style={styles.tap}>
            <ActivityIndicator size="small" color={theme.accent} />
          </View>
        ) : (
          <Tap icon="refresh" label={t("refresh")} onPress={() => refresh()} />
        )}
        <Tap icon="settings" label={t("settings")} onPress={() => setOpen(true)} />
      </>
    );
  const fix = problem && <Repair problem={problem} say={t("fixSay", { title: title ?? now.asks, api })} />;
  return (
    <View style={styles.whole}>
      {view ? (
        <WrittenAs.Provider value={here}>
          <FrameActions.Provider value={actions}>{children(view)}</FrameActions.Provider>
        </WrittenAs.Provider>
      ) : (
        <Frame title={title} actions={actions}>
          {now.state === "ask" ? (
            <>
              <Small>{t("ask", { asks: now.asks, api })}</Small>
              <Button label={t("allow")} busy={again.isPending} onPress={() => refresh(true)} />
            </>
          ) : problem ? (
            <>
              <Said tone="warn">{t(`problems.${problem}`, { api })}</Said>
              {fix}
            </>
          ) : (
            <Small>{t("empty", { api })}</Small>
          )}
        </Frame>
      )}
      {now.state !== "ask" && now.read_at && (
        <Small>{`${api} · ${format.relativeTime(new Date(now.read_at), Date.now())}`}</Small>
      )}
      {view && problem && (
        <>
          <Said tone="warn">{`${t(`problems.${problem}`, { api })} ${t("stale")}`}</Said>
          {fix}
        </>
      )}
      <Times open={open} onClose={() => setOpen(false)} now={now} api={api} onChange={change} />
    </View>
  );
}

function Tap({ icon, label, onPress }: { icon: IconName; label: string; onPress: () => void }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      hitSlop={6}
      onPress={onPress}
      style={styles.tap}
    >
      <Icon name={icon} color={theme.muted} size={18} />
    </Pressable>
  );
}

/** How long what was read is kept, and how often it is read again: as the assistant set it, until changed. */
function Times({
  open,
  onClose,
  now,
  api,
  onChange,
}: {
  open: boolean;
  onClose: () => void;
  now: Followed;
  api: string;
  onChange: (times: { keep: number; every: number }) => void;
}) {
  const t = useTranslations("views.live");
  const tv = useTranslations("views");
  const options = (choices: readonly number[], own: number, none: string) =>
    withOwn(choices, own).map((seconds) => {
      const { unit, n } = inUnits(seconds);
      return { value: String(seconds), label: seconds ? t(unit, { n }) : none };
    });
  return (
    <Sheet open={open} title={t("settings")} close={tv("close")} onClose={onClose}>
      <Small>{`${api} · ${now.asks}`}</Small>
      <Pick
        label={t("keep")}
        options={options(KEEP_CHOICES, now.keep, t("keepNone"))}
        chosen={[String(now.keep)]}
        onChange={([v]) => v && onChange({ keep: Number(v), every: now.every })}
      />
      <Small>{t("keepHelp", { api })}</Small>
      <Pick
        label={t("every")}
        options={options(EVERY_CHOICES, now.every, t("everyNone"))}
        chosen={[String(now.every)]}
        onChange={([v]) => v && onChange({ keep: now.keep, every: Number(v) })}
      />
      <Small>{t("everyHelp")}</Small>
      <Small>{t("readsOnly")}</Small>
    </Sheet>
  );
}

/** What came of a press, or why nothing can be read: a sign in its tone, and words. */
function Said({ tone, children }: { tone: "ok" | "warn"; children: string }) {
  const theme = useTheme();
  return (
    <View style={styles.said} accessibilityLiveRegion="polite">
      <Icon name={tone === "ok" ? "check" : "alert"} color={theme[tone]} size={16} />
      <Text style={[styles.saidText, { color: theme.text }]}>{children}</Text>
    </View>
  );
}

/** The way out of a problem: its screen, on the site, or the assistant that wrote the view. */
function Repair({ problem, say }: { problem: LiveProblem; say: string }) {
  const t = useTranslations("views.live");
  const { ask, asking } = useAnswer();
  const { session } = useApp();
  const by = repairedBy(problem);
  if (!by) return null;
  if (by === "assistant")
    return <Button kind="plain" small label={t("fix")} disabled={asking} onPress={() => ask(say)} />;
  const site = session?.instance.url.replace(/\/$/, "");
  return site ? (
    <Button
      kind="plain"
      small
      label={t(by)}
      onPress={() => void Linking.openURL(`${site}/account/${by}`).catch(() => undefined)}
    />
  ) : null;
}

type Outcome = { done: string } | { problem: LiveProblem; api: string; said: string | null; title: string };

/** A button that sends to an API: says where it goes before the first time, then what came of it. */
export function useSend() {
  const t = useTranslations("views.live");
  const tc = useTranslations("common");
  const failure = useFailure();
  const client = useApi();
  const qc = useQueryClient();
  const { id, written } = useAnswer();
  const { demo } = useApp();
  const view = useContext(WrittenAs);
  const [sending, setSending] = useState(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);

  const agreed = (pressed: Schemas["AnswerButtonPressed"], api: string, label: string) =>
    new Promise<boolean>((resolve) => {
      const words = [
        pressed.asks,
        ...(pressed.fields.length ? [t("sendFields", { fields: pressed.fields.join(", ") })] : []),
        t("sendWritten"),
        t(pressed.every_time ? "sendEach" : "sendOnce"),
      ];
      Alert.alert(
        t("sendTitle", { api }),
        words.join("\n\n"),
        [
          { text: tc("cancel"), style: "cancel", onPress: () => resolve(false) },
          {
            text: label,
            style: pressed.every_time ? "destructive" : "default",
            onPress: () => resolve(true),
          },
        ],
        { cancelable: true, onDismiss: () => resolve(false) },
      );
    });

  const send = async (button: {
    label: string;
    api: string;
    item?: number;
    action: number;
    values?: Record<string, FormValue>;
  }): Promise<boolean> => {
    if (!view || sending) return false;
    const { label, api, item, action, values = {} } = button;
    const press = (approve: boolean) =>
      unwrap(
        client.POST("/api/v1/runs/{id}/press", {
          ...at(id),
          body: { name: view.name, body: view.body, read_at: view.readAt, item, action, values, approve },
        }),
      );
    setOutcome(null);
    setSending(true);
    try {
      let pressed = await press(false);
      const name = pressed.api?.name ?? api;
      if (pressed.state === "ask") {
        if (!(await agreed(pressed, name, label))) return false;
        pressed = await press(true);
      }
      if (pressed.state !== "done") {
        const problem = liveProblem(pressed.problem) ?? "refused";
        setOutcome({ problem, api: name, said: pressed.said ?? null, title: label });
        return false;
      }
      setOutcome({ done: pressed.done ?? t("sentTo", { api: name }) });
      void qc.invalidateQueries({ queryKey: ["live", id] });
      return true;
    } catch (e) {
      const changed = e instanceof ApiError && e.status === 409;
      if (changed) void qc.invalidateQueries({ queryKey: ["live", id] });
      Alert.alert(changed ? t("changed") : failure(e));
      return false;
    } finally {
      setSending(false);
    }
  };
  return { send, sending, outcome, forget: () => setOutcome(null), off: !view || !written || !!demo };
}

/** What came of a press, under the button. */
export function Came({ outcome }: { outcome: Outcome | null }) {
  const t = useTranslations("views.live");
  if (!outcome) return null;
  if ("done" in outcome) return <Said tone="ok">{outcome.done}</Said>;
  const { problem, api, said, title } = outcome;
  const words = [t(`problems.${problem}`, { api }), ...(said ? [t("said", { api, said })] : [])];
  return (
    <>
      <Said tone="warn">{words.join(" ")}</Said>
      <Repair problem={problem} say={t("fixSaySend", { title, api })} />
    </>
  );
}

const styles = StyleSheet.create({
  whole: { gap: 6 },
  tap: { width: 32, height: 32, alignItems: "center", justifyContent: "center" },
  said: { flexDirection: "row", alignItems: "flex-start", gap: 6 },
  saidText: { flex: 1, fontSize: 14, lineHeight: 19 },
});
