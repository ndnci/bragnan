/** The person's own backups (ADR-0136): make one, go back to one, follow it. */
import { useEffect, useRef, useState } from "react";
import { ActivityIndicator, Alert, StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { changesOf, COUNTED, underWay } from "@bragnan/client/backups";
import { passwordDue, saysNoPassword } from "@bragnan/client";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import {
  Actions,
  Badge,
  Button,
  Card,
  Field,
  IconButton,
  Label,
  Note,
  Notice,
  Screen,
  Title,
} from "@/ui/kit";
import { Sheet } from "@/ui/Sheet";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

type Backup = Schemas["MemberBackup"];
type Restore = Schemas["MemberRestore"];

const LEFT = ["account", "rights", "connections", "money", "private", "outside"] as const;

/** 23 December 2026, 21:40. */
function useMoment() {
  const format = useFormatter();
  return (at: string) => format.dateTime(new Date(at), { dateStyle: "long", timeStyle: "short" });
}

/** Why the server said no, in words. */
function useWhy() {
  const t = useTranslations("shared.backups.why");
  const failure = useFailure();
  return (e: unknown) => {
    const code = e instanceof ApiError ? e.fields.find((f) => t.has(f.code as "incorrect"))?.code : null;
    return code ? t(code as "incorrect") : failure(e);
  };
}

export default function Backups() {
  const t = useTranslations("shared.backups");
  const tc = useTranslations("common");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const why = useWhy();
  const moment = useMoment();
  const key = ["backups", instance?.id];
  const [asked, setAsked] = useState<Backup>();
  const data = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/backups")),
    refetchInterval: (q) =>
      q.state.data?.backups.some(underWay) || q.state.data?.restores.some(underWay) ? 1000 : false,
  });
  const again = () => void qc.invalidateQueries({ queryKey: key });
  const make = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/backups")),
    onSuccess: again,
  });
  const forget = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/backups/{id}", { params: { path: { id } } })),
    onSuccess: again,
  });
  const backups = data.data?.backups ?? [];
  const last = data.data?.restores[0];
  const going = !!last && underWay(last);
  const full =
    backups.filter((b) => b.reason === "asked" && b.status !== "failed").length >= (data.data?.at_most ?? 1);

  // What any screen shows may have changed.
  const was = useRef(going);
  useEffect(() => {
    if (was.current && !going) void qc.invalidateQueries();
    was.current = going;
  }, [going, qc]);

  const remove = (b: Backup) =>
    Alert.alert(t("delete"), t("deleteConfirm", { date: moment(b.created_at) }), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("delete"), style: "destructive", onPress: () => forget.mutate(b.id) },
    ]);
  const failed = make.error ?? forget.error ?? data.error;

  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      {last && <Going last={last} />}
      <Note>{t("intro")}</Note>
      <Actions end>
        <Button
          small
          icon="plus"
          label={t("now")}
          busy={make.isPending || backups.some(underWay)}
          disabled={!data.data || full || going}
          onPress={() => make.mutate()}
        />
      </Actions>
      {(full || going) && <Notice>{going ? t("why.going_back") : t("full")}</Notice>}
      {failed && <Notice tone="danger">{why(failed)}</Notice>}
      {data.isLoading && <SkeletonRows />}
      {data.data && backups.length === 0 && <Note>{t("empty")}</Note>}
      {backups.map((b) => (
        <One
          key={b.id}
          backup={b}
          off={going || forget.isPending}
          onRestore={() => setAsked(b)}
          onRemove={() => remove(b)}
        />
      ))}
      <Note>{t("byItself")}</Note>
      <Title>{t("left.title")}</Title>
      <Note>{t("left.intro")}</Note>
      {LEFT.map((what) => (
        <Note key={what}>{`•  ${t(`left.${what}`)}`}</Note>
      ))}
      <Ask
        backup={asked}
        password={data.data?.needs_password ? (data.data.has_password ? "asked" : "none") : "recent"}
        onClose={() => setAsked(undefined)}
        onStarted={() => {
          setAsked(undefined);
          again();
        }}
      />
    </Screen>
  );
}

function One({
  backup: b,
  off,
  onRestore,
  onRemove,
}: {
  backup: Backup;
  off: boolean;
  onRestore: () => void;
  onRemove: () => void;
}) {
  const t = useTranslations("shared.backups");
  const format = useFormatter();
  const moment = useMoment();
  const size = (bytes: number) =>
    format.number(bytes / 1e6, {
      style: "unit",
      unit: "megabyte",
      maximumFractionDigits: bytes < 1e7 ? 1 : 0,
    });
  const counts = COUNTED.filter((k) => b.counts[k] > 0);
  return (
    <Card>
      <View style={styles.words}>
        <Label>{moment(b.created_at)}</Label>
        <Badge tone={b.reason === "asked" ? "accent" : "muted"}>{t(`reasons.${b.reason}`)}</Badge>
      </View>
      {underWay(b) ? (
        <Note>{t("making")}</Note>
      ) : b.status === "failed" ? (
        <Notice tone="danger">{t("failed")}</Notice>
      ) : (
        <>
          <Note>
            {counts.length > 0
              ? counts.map((k) => t(`counts.${k}`, { count: b.counts[k] })).join(" · ")
              : t("nothing")}
          </Note>
          <Note>
            {[
              t("size", { size: size(b.bytes) }),
              b.held_bytes > 0 ? t("held", { size: size(b.held_bytes) }) : null,
            ]
              .filter(Boolean)
              .join(" · ")}
          </Note>
        </>
      )}
      {!underWay(b) && (
        <Actions end>
          {b.status === "ready" && (
            <Button
              small
              kind="neutral"
              icon="restore"
              label={t("restore")}
              disabled={off}
              onPress={onRestore}
            />
          )}
          <IconButton icon="trash" tone="danger" label={t("delete")} disabled={off} onPress={onRemove} />
        </Actions>
      )}
    </Card>
  );
}

/** Says what going back does, asks for the password when the sign-in is not recent, then starts it. */
function Ask({
  backup,
  password: needs,
  onClose,
  onStarted,
}: {
  backup: Backup | undefined;
  /** `none`: this account has no password, and the sign-in is not recent. */
  password: "recent" | "asked" | "none";
  onClose: () => void;
  onStarted: () => void;
}) {
  const t = useTranslations("shared.backups.ask");
  const api = useApi();
  const qc = useQueryClient();
  const why = useWhy();
  const moment = useMoment();
  const theme = useTheme();
  const [password, setPassword] = useState("");
  const restore = useMutation({
    mutationFn: (id: string) =>
      unwrap(
        api.POST("/api/v1/backups/{id}/restore", {
          params: { path: { id } },
          body: { password: needs === "asked" ? password : null },
        }),
      ),
    onSuccess: () => {
      setPassword("");
      onStarted();
    },
    // The sign-in was recent when the list was read: the field comes with what is read now.
    onError: (e) => {
      if (passwordDue(e)) void qc.invalidateQueries({ predicate: (q) => saysNoPassword(q.state.data) });
    },
  });
  const close = () => {
    setPassword("");
    restore.reset();
    onClose();
  };
  const lines = [
    { icon: "plus", color: theme.ok, text: t("back") },
    { icon: "write", color: theme.accent, text: t("changed") },
    { icon: "close", color: theme.danger, text: t("removed") },
  ] as const;
  const tc = useTranslations("common");
  return (
    <Sheet
      scrolls
      open={!!backup}
      title={backup ? t("title", { date: moment(backup.created_at) }) : ""}
      close={tc("cancel")}
      onClose={close}
    >
      {needs === "none" ? (
        <Label>{t("signInAgain")}</Label>
      ) : (
        <>
          <Label>{t("intro")}</Label>
          {lines.map((l) => (
            <View key={l.icon} style={styles.line}>
              <Icon name={l.icon} color={l.color} size={18} />
              <Text style={[styles.lineText, { color: theme.text }]}>{l.text}</Text>
            </View>
          ))}
          <Note tone="ok">{t("safe")}</Note>
          <Note>{t("wait")}</Note>
          {needs === "asked" && (
            <Field
              label={t("password")}
              value={password}
              onChangeText={setPassword}
              secureTextEntry
              autoComplete="current-password"
              textContentType="password"
              autoCapitalize="none"
            />
          )}
          {restore.isError && <Notice tone="danger">{why(restore.error)}</Notice>}
          <Button
            label={t("confirm")}
            busy={restore.isPending}
            disabled={needs === "asked" && !password}
            onPress={() => backup && restore.mutate(backup.id)}
          />
        </>
      )}
    </Sheet>
  );
}

/** The last time, while it goes on and for a day after. */
function Going({ last }: { last: Restore }) {
  const t = useTranslations("shared.backups.going");
  const tr = useTranslations("shared.backups.reasons");
  const tw = useTranslations("shared.backups.why");
  const format = useFormatter();
  const moment = useMoment();
  const theme = useTheme();
  const [now] = useState(() => Date.now());
  const running = underWay(last);
  const failed = last.status === "failed";
  if (!running && last.finished_at && now - new Date(last.finished_at).getTime() > 24 * 3600 * 1000)
    return null;
  const all = changesOf(last.report);
  const said = (["back", "changed", "removed"] as const).filter((k) => all[k] > 0);
  return (
    <Card style={{ borderColor: failed ? theme.danger : running ? theme.accent : theme.ok }}>
      <View style={styles.line} accessibilityLiveRegion="polite">
        {running && <ActivityIndicator color={theme.accent} />}
        <Text style={[styles.lineText, styles.strong, { color: theme.text }]}>
          {t(running ? "title" : failed ? "titleFailed" : "titleDone", { date: moment(last.backup_at) })}
        </Text>
      </View>
      {running && <Note>{t(last.before_id ? "running" : "saving")}</Note>}
      {failed && (
        <Notice tone="danger">
          {[
            last.error && tw.has(last.error as "incorrect") ? tw(last.error as "incorrect") : null,
            t("nothingChanged"),
          ]
            .filter(Boolean)
            .join(" ")}
        </Notice>
      )}
      {!running && !failed && (
        <>
          {said.length === 0 && <Note>{t("same")}</Note>}
          {said.map((k) => (
            <Note key={k}>{t(k, { count: all[k] })}</Note>
          ))}
          {last.finished_at && (
            <Note>
              {t("comeBack", {
                reason: tr("before_restore"),
                time: format.relativeTime(new Date(last.finished_at), new Date(now)),
              })}
            </Note>
          )}
        </>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({
  words: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 10 },
  lineText: { flex: 1, fontSize: 15, lineHeight: 21 },
  strong: { fontWeight: "600" },
});
