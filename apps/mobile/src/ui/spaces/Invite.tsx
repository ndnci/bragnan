/** Inviting into a shared space (ADR-0302): somebody who has an account here, found by name, or anybody by their address. */
import { useState } from "react";
import { ScrollView, Share, StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useFoundPeople, useInviteByEmail, useInvitePerson, type FoundPerson } from "@/people";
import type { Space } from "@/spaces";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Actions, Button, Field, Label, Note, Notice, Toggle } from "../kit";
import { Pick, PickFound } from "../Pick";
import { Segments } from "../Segments";
import { Sheet } from "../Sheet";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";

/** What somebody can be invited as: who owns a space is decided once they are in it. */
const ROLES = ["admin", "member", "viewer"] as const;
type Role = (typeof ROLES)[number];

export function Invite({ space, open, onClose }: { space: Space; open: boolean; onClose: () => void }) {
  const t = useTranslations("shared.people");
  const tc = useTranslations("common");
  return (
    <Sheet open={open} title={t("inviteTo", { name: space.name })} close={tc("cancel")} onClose={onClose}>
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.fields}>
        {/* Its content goes with the sheet: each time it is opened, it begins again. */}
        {open && <Ways space={space} onDone={onClose} />}
      </ScrollView>
    </Sheet>
  );
}

function Ways({ space, onDone }: { space: Space; onDone: () => void }) {
  const t = useTranslations("shared.people");
  const [by, setBy] = useState<"account" | "email">("account");
  return (
    <>
      <Segments
        label={t("inviteBy")}
        value={by}
        options={[
          { value: "account", label: t("byAccount") },
          { value: "email", label: t("byEmail") },
        ]}
        onChange={setBy}
      />
      {by === "account" ? (
        <ByName space={space} onDone={onDone} onEmail={() => setBy("email")} />
      ) : (
        <ByEmail space={space} onDone={onDone} />
      )}
    </>
  );
}

function RoleField({ value, onChange }: { value: Role; onChange: (role: Role) => void }) {
  const t = useTranslations("shared.people");
  return (
    <Pick
      titled
      label={t("role")}
      options={ROLES.map((r) => ({ value: r, label: t(`roles.${r}`), note: t(`rolesInfo.${r}`) }))}
      chosen={[value]}
      onChange={([r]) => onChange((r as Role | undefined) ?? "member")}
    />
  );
}

function ByName({ space, onDone, onEmail }: { space: Space; onDone: () => void; onEmail: () => void }) {
  const t = useTranslations("shared.people");
  const failure = useFailure();
  const invite = useInvitePerson(space.id);
  const [q, setQ] = useState("");
  const found = useFoundPeople(space.id, q);
  const [chosen, setChosen] = useState<FoundPerson | null>(null);
  const [role, setRole] = useState<Role>("member");
  const people = found.data ?? [];
  if (found.isPending) return <SkeletonRows />;
  if (found.isSuccess && !found.isPlaceholderData && !q && people.length === 0)
    return (
      <>
        <Note>{t("nobodyToFind")}</Note>
        <Button label={t("byEmail")} onPress={onEmail} />
      </>
    );
  return (
    <>
      <Label>{t("person")}</Label>
      <PickFound
        label={t("person")}
        value={chosen?.display_name ?? ""}
        options={people.map((p) => ({
          value: p.id,
          label: p.display_name,
          note: p.invited ? t("alreadyInvited") : undefined,
          disabled: p.invited,
        }))}
        nothing={found.isError ? failure(found.error) : t("personNone")}
        searching={found.isPlaceholderData}
        onSearch={setQ}
        onPick={(id) => setChosen(people.find((p) => p.id === id) ?? null)}
      />
      <Note>{t("personAbout")}</Note>
      <RoleField value={role} onChange={setRole} />
      {invite.isError && <Notice tone="danger">{failure(invite.error)}</Notice>}
      <Button
        label={t("inviteShort")}
        busy={invite.isPending}
        disabled={!chosen}
        onPress={() => chosen && invite.mutate({ user_id: chosen.id, role }, { onSuccess: onDone })}
      />
    </>
  );
}

function ByEmail({ space, onDone }: { space: Space; onDone: () => void }) {
  const t = useTranslations("shared.people");
  const theme = useTheme();
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const invite = useInviteByEmail();
  const [email, setEmail] = useState("");
  const [role, setRole] = useState<Role>("member");
  const [send, setSend] = useState(true);
  const settings = useQuery({
    queryKey: ["settings", instance?.id, "notifications"],
    queryFn: () => unwrap(api.GET("/api/v1/notifications/settings")),
  });
  // A server that sends no email says so: the link is given by hand.
  const sends = settings.data?.available.email === true;
  const made = invite.data;
  if (made) {
    const sent = made.email?.sent === true;
    return (
      <>
        {sent ? (
          <Note tone="ok">{t("emailSent", { email })}</Note>
        ) : (
          made.email && <Notice>{t("emailNotSent")}</Notice>
        )}
        <Note>{t(sent ? "linkToo" : "linkHelp")}</Note>
        <Text selectable style={{ color: theme.text }}>
          {made.link}
        </Text>
        <Actions end>
          <Button kind="neutral" label={t("done")} onPress={onDone} />
          <Button
            icon="send"
            label={t("shareLink")}
            onPress={() => void Share.share({ message: made.link }).catch(() => undefined)}
          />
        </Actions>
      </>
    );
  }
  return (
    <>
      <Field
        label={t("email")}
        value={email}
        onChangeText={setEmail}
        keyboardType="email-address"
        autoCapitalize="none"
        autoComplete="off"
        autoCorrect={false}
      />
      <RoleField value={role} onChange={setRole} />
      {sends && (
        <View style={styles.line}>
          <View style={styles.words}>
            <Text style={{ color: theme.text }}>{t("sendEmail")}</Text>
            <Note>{t("sendEmailHelp")}</Note>
          </View>
          <Toggle label={t("sendEmail")} value={send} onChange={setSend} />
        </View>
      )}
      {invite.isError && <Notice tone="danger">{failure(invite.error)}</Notice>}
      <Button
        label={t(sends && send ? "sendInvitation" : "createLink")}
        busy={invite.isPending}
        disabled={!email.trim()}
        onPress={() =>
          invite.mutate({ email: email.trim(), workspace_id: space.id, role, send_email: sends && send })
        }
      />
    </>
  );
}

const styles = StyleSheet.create({
  fields: { gap: 12, paddingBottom: 12 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  words: { flex: 1, gap: 2 },
});
