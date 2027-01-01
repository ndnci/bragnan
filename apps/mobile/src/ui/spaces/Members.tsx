/** Who is in a shared space, with their role, and who is invited into it. */
import { useState } from "react";
import { Alert, ScrollView, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import {
  useEndInvitation,
  useMembers,
  useRemoveMember,
  useSentInvitations,
  useSetMemberRole,
  type Invitation,
  type Member,
} from "@/people";
import type { Space } from "@/spaces";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Badge, Button, Card, Heading, IconButton, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { Invite } from "./Invite";

const ROLES = ["owner", "admin", "member", "viewer"] as const;
const isRole = (role: string) => ROLES.find((r) => r === role) ?? "member";

/** Whether the person runs the space: they invite, give roles and change what is set for everybody. */
export const runs = (space: Space) => space.role === "owner" || space.role === "admin";

export function Members({ space }: { space: Space }) {
  const t = useTranslations("shared.people");
  const failure = useFailure();
  const members = useMembers(space.id);
  const sent = useSentInvitations();
  const [inviting, setInviting] = useState(false);
  const waiting = sent.data?.filter((i) => i.workspace_id === space.id) ?? [];
  return (
    <ScrollView contentContainerStyle={styles.body}>
      {runs(space) && (
        <Button
          icon="plus"
          label={t("inviteShort")}
          onPress={() => setInviting(true)}
          accessibilityHint={t("inviteTo", { name: space.name })}
        />
      )}
      {members.isError && <Notice tone="danger">{failure(members.error)}</Notice>}
      {members.isPending && <SkeletonRows />}
      {members.data?.map((m) => (
        <One key={m.user_id} member={m} space={space} />
      ))}
      {waiting.length > 0 && <Heading icon="mail">{t("sent")}</Heading>}
      {waiting.map((i) => (
        <Waiting key={i.id} invitation={i} />
      ))}
      <Invite space={space} open={inviting} onClose={() => setInviting(false)} />
    </ScrollView>
  );
}

function One({ member: m, space }: { member: Member; space: Space }) {
  const t = useTranslations("shared.people");
  const theme = useTheme();
  const router = useRouter();
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const setRole = useSetMemberRole(space.id);
  const remove = useRemoveMember(space.id);
  const self = m.user_id === me.data?.user.id;
  // As on the web: only an owner changes another owner, and makes one.
  const owns = space.role === "owner";
  const editable = runs(space) && !self && (owns || m.role !== "owner");
  const failed = (e: Error) => Alert.alert(failure(e));
  const ask = () => {
    const sure = self ? "sureLeave" : "sureRemove";
    const named = { name: m.display_name, place: space.name };
    Alert.alert(t(`${sure}.title`, named), t(`${sure}.what`, named), [
      { text: t("cancel"), style: "cancel" },
      {
        text: t(`${sure}.do`),
        style: "destructive",
        onPress: () =>
          remove.mutate(m.user_id, {
            onSuccess: () => self && router.dismissTo("/spaces"),
            onError: failed,
          }),
      },
    ]);
  };
  return (
    <Card>
      <View style={styles.head}>
        <View style={styles.words}>
          <Text style={[styles.name, { color: theme.text }]}>{m.display_name}</Text>
          <Note>{m.email}</Note>
        </View>
        {!editable && <Badge tone="muted">{t(`roles.${isRole(m.role)}`)}</Badge>}
        {editable && (
          <IconButton icon="close" label={t("removeWho", { name: m.display_name })} onPress={ask} />
        )}
      </View>
      {editable && (
        <Pick
          label={t("roleOf", { name: m.display_name })}
          options={ROLES.filter((r) => owns || r !== "owner").map((r) => ({
            value: r,
            label: t(`roles.${r}`),
            note: t(`rolesInfo.${r}`),
          }))}
          chosen={[m.role]}
          onChange={([role]) =>
            role && role !== m.role && setRole.mutate({ user: m.user_id, role }, { onError: failed })
          }
        />
      )}
      {self && (
        <View style={styles.start}>
          <Button small kind="danger" label={t("leave")} busy={remove.isPending} onPress={ask} />
        </View>
      )}
    </Card>
  );
}

function Waiting({ invitation: i }: { invitation: Invitation }) {
  const t = useTranslations("shared.people");
  const format = useFormatter();
  const theme = useTheme();
  const failure = useFailure();
  const end = useEndInvitation();
  const name = i.invitee_name ?? i.email ?? "";
  // One by email has a link; who was found here accepts in the app.
  const sure = i.invitee_id ? "sureRevokeHere" : "sureRevoke";
  const ask = () =>
    Alert.alert(t(`${sure}.title`, { name }), t(`${sure}.what`), [
      { text: t("cancel"), style: "cancel" },
      {
        text: t(`${sure}.do`),
        style: "destructive",
        onPress: () => end.mutate(i.id, { onError: (e: Error) => Alert.alert(failure(e)) }),
      },
    ]);
  return (
    <Card>
      <Text style={[styles.name, { color: theme.text }]}>{name}</Text>
      <Note>
        {[
          t(`roles.${isRole(i.role)}`),
          t("expires", { date: format.dateTime(new Date(i.expires_at), { dateStyle: "medium" }) }),
          i.invitee_id && t("toldHere"),
        ]
          .filter(Boolean)
          .join(" · ")}
      </Note>
      <View style={styles.start}>
        <Button small kind="danger" label={t("revoke")} busy={end.isPending} onPress={ask} />
      </View>
    </Card>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 10 },
  head: { flexDirection: "row", alignItems: "center", gap: 10 },
  words: { flex: 1, gap: 2 },
  start: { alignItems: "flex-start" },
  name: { fontSize: 16, fontWeight: "600" },
});
