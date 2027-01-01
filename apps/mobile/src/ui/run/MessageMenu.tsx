/** What can be done with a message of one's own: read all of it, copy it, change it, make its request urgent while it
 *  works, or delete it with its answer. */
import { useRef } from "react";
import { Alert, Pressable, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ApiError, unwrap } from "@bragnan/sdk";
import { sayDeleted } from "@/deleted";
import { useApi, useApp } from "@/state";
import { Text } from "@/ui/Text";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { useUrgentRule } from "../composer/message";

/** Something to do with a message. */
interface Action {
  id: string;
  label: string;
  icon: IconName;
  danger?: boolean;
  /** Why it cannot be done now. */
  off?: string;
  /** What it does, when its name alone does not say it. */
  about?: string;
  run: () => void;
}

/** How a request is launched again. */
export interface Again {
  /** It failed or was stopped: it can go on with what it had found. */
  goesOn: boolean;
  /** Its message can be answered from the beginning. */
  anew: boolean;
  launch: (anew: boolean) => void;
}

/** Deletes a request with its answer once the person has confirmed it. */
function useDeleteRequest(run: string, onDeleted?: () => void) {
  const t = useTranslations("shared.message");
  const tc = useTranslations("common");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const failure = useFailure();
  const remove = async () => {
    try {
      await unwrap(api.DELETE("/api/v1/runs/{id}", { params: { path: { id: run } } }));
    } catch (e) {
      Alert.alert(t("delete"), e instanceof ApiError && e.code === "conflict" ? t("working") : failure(e));
      return;
    }
    for (const key of ["board", "topics", "topic"])
      void qc.invalidateQueries({ queryKey: [key], refetchType: key === "topic" ? "none" : "active" });
    qc.removeQueries({ queryKey: ["request", instance?.id, run] });
    sayDeleted(run);
    onDeleted?.();
  };
  return () =>
    Alert.alert(t("sure"), t("about"), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("delete"), style: "destructive", onPress: () => void remove() },
    ]);
}

/** Marks the request as urgent while it works, or not any more (ADR-0172). An older instance does not know it. */
function useUrgent(run: string, asked: boolean): Action[] {
  const t = useTranslations("shared.urgent");
  const api = useApi();
  const { instance } = useApp();
  const failure = useFailure();
  const rule = useUrgentRule();
  const params = { params: { path: { id: run } } };
  const now = useQuery({
    queryKey: ["request", instance?.id, run, "urgent"],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", params)),
    enabled: asked && rule !== null,
    staleTime: 0,
  });
  if (!asked || rule === null) return [];
  const urgent = now.data?.urgent ?? false;
  return [
    {
      id: "urgent",
      label: t(urgent ? "unmark" : "mark"),
      icon: "urgent",
      off: !urgent && rule === "off" ? t("hint.off") : undefined,
      run: () => {
        unwrap(api.PUT("/api/v1/runs/{id}/urgent", { ...params, body: { urgent: !urgent } })).catch(
          (e: unknown) => Alert.alert(t("title"), failure(e)),
        );
      },
    },
  ];
}

export function MessageMenu({
  runId,
  open,
  busy,
  onWhole,
  onCopy,
  again,
  onEdit,
  onCompare,
  onDeleted,
  onClose,
}: {
  runId: string;
  open: boolean;
  /** It is not over. */
  busy: boolean;
  /** Shows all of it, when the message has only its start. */
  onWhole?: () => void;
  onCopy: () => void;
  /** Launches the request again; none while it works. */
  again?: Again;
  /** Asks it again in other words, where the conversation is; not there where it is turned off. */
  onEdit?: () => void;
  /** Asks it to other models too, where the conversation is; not there where it is turned off. */
  onCompare?: () => void;
  onDeleted?: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.message");
  const tr = useTranslations("shared.reading");
  const tc = useTranslations("common");
  const theme = useTheme();
  const remove = useDeleteRequest(runId, onDeleted);
  const urgent = useUrgent(runId, open && busy);
  /** An iPhone asks nothing before the sheet has left the screen. */
  const chosen = useRef<(() => void) | null>(null);
  const actions: Action[] = [
    ...(onWhole ? [{ id: "whole", label: t("whole"), icon: "file" as const, run: onWhole }] : []),
    { id: "copy", label: tr("asked"), icon: "copy", run: onCopy },
    ...(again?.goesOn && !busy
      ? [
          {
            id: "goOn",
            label: t("again.name"),
            icon: "refresh" as const,
            about: t("again.goesOn"),
            run: () => again.launch(false),
          },
        ]
      : []),
    ...(again?.anew && !busy
      ? [
          {
            id: "anew",
            label: t(again.goesOn ? "again.anew" : "again.name"),
            icon: "refresh" as const,
            about: t("again.about"),
            run: () => again.launch(true),
          },
        ]
      : []),
    ...(onEdit
      ? [
          {
            id: "edit",
            label: t("edit"),
            icon: "pencil" as const,
            off: busy ? t("editWorking") : undefined,
            run: onEdit,
          },
        ]
      : []),
    ...(onCompare
      ? [
          {
            id: "compare",
            label: t("compare.menu"),
            icon: "columns" as const,
            off: busy ? t("compare.working") : undefined,
            run: onCompare,
          },
        ]
      : []),
    ...urgent,
    {
      id: "delete",
      label: t("delete"),
      icon: "trash",
      danger: true,
      off: busy ? t("working") : undefined,
      run: remove,
    },
  ];
  return (
    <Sheet
      scrolls
      open={open}
      title={t("options")}
      close={tc("cancel")}
      onClose={onClose}
      onGone={() => {
        chosen.current?.();
        chosen.current = null;
      }}
    >
      <View>
        {actions.map(({ id, label, icon, danger, off, about, run }) => (
          <Pressable
            key={id}
            accessibilityRole="button"
            accessibilityLabel={label}
            accessibilityHint={off ?? about}
            accessibilityState={{ disabled: !!off }}
            disabled={!!off}
            onPress={() => {
              chosen.current = run;
              onClose();
            }}
            style={({ pressed }) => [styles.action, { opacity: off ? 0.5 : pressed ? 0.6 : 1 }]}
          >
            <Icon name={icon} color={danger ? theme.danger : theme.text} size={20} />
            <View style={styles.words}>
              <Text style={[styles.label, { color: danger ? theme.danger : theme.text }]}>{label}</Text>
              {!!(off ?? about) && <Text style={[styles.off, { color: theme.muted }]}>{off ?? about}</Text>}
            </View>
          </Pressable>
        ))}
      </View>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  action: { minHeight: 48, flexDirection: "row", alignItems: "center", gap: 14, paddingVertical: 8 },
  words: { flex: 1 },
  label: { fontSize: 16, lineHeight: 22 },
  off: { fontSize: 13, lineHeight: 18 },
});
