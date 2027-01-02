/** What a home gathers, who opens it, and the home itself (ADR-0309), as on the web. */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { HOME_ROLES, isHomeSystem, mayIn, type ConnectedHome, type GivenRole } from "@bragnan/client/home";
import {
  useAddHub,
  useCreateHome,
  useDeleteHome,
  useHomeShares,
  useLeaveHome,
  useRemoveHub,
  useRenameHome,
  useShareHome,
  useStopSharingHome,
} from "@/home";
import { Face } from "../Face";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Badge, Button, Field, IconButton, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { useConnections } from "../pages/ApiFields";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";

const isGiven = (v: string | undefined): v is GivenRole => HOME_ROLES.some((r) => r === v);
const idOf = (one: { user_id?: string | null; workspace_id?: string | null }) =>
  (one.workspace_id ?? one.user_id)!;

/** Asks first, with what happens then. */
function useAsk() {
  const t = useTranslations("shared.pages.sure");
  const tp = useTranslations("shared.pages");
  return (what: "home" | "homeSystem" | "homeShare" | "homeLeave", name: string, act: () => void) =>
    Alert.alert(t(`${what}.title`, { name }), t(`${what}.what`), [
      { text: tp("cancel"), style: "cancel" },
      { text: t(`${what}.do`), style: "destructive", onPress: act },
    ]);
}

export function HomeSystems({ home, onConnect }: { home: ConnectedHome; onConnect: () => void }) {
  const t = useTranslations("shared.homes");
  const theme = useTheme();
  const failure = useFailure();
  const ask = useAsk();
  const remove = useRemoveHub(home.id);
  const add = useAddHub(home.id);
  const there = new Set(home.hubs.map((h) => h.connection_id));
  const ready = (useConnections().data ?? []).filter(
    (c) => isHomeSystem(c.setup?.service) && !there.has(c.id),
  );
  const failed = remove.error ?? add.error;
  const card = [styles.card, { borderColor: theme.line, backgroundColor: theme.surface }];
  return (
    <>
      <Note>{t("settings.systemsAbout")}</Note>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {home.hubs.map((h) => (
        <View key={h.number} style={card}>
          <View style={styles.line}>
            <Icon name="router" color={theme.accent} size={20} />
            <View style={styles.said}>
              <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                {h.name}
              </Text>
              <Note>{h.mine ? t("settings.byYou") : t("settings.by", { name: h.connected_by })}</Note>
            </View>
            {!h.commands && <Badge tone="muted">{t("settings.reads")}</Badge>}
            <IconButton
              icon="close"
              label={t("settings.remove", { name: h.name })}
              disabled={remove.isPending}
              onPress={() => ask("homeSystem", h.name, () => remove.mutate(h.number))}
            />
          </View>
          {!h.commands && <Note>{t("settings.readsAbout")}</Note>}
        </View>
      ))}
      {ready.map((c) => (
        <View key={c.id} style={card}>
          <View style={styles.line}>
            <View style={styles.said}>
              <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                {c.name}
              </Text>
              <Note>{t("connect.yours")}</Note>
            </View>
            <Button
              small
              kind="light"
              label={t("connect.put")}
              busy={add.isPending && add.variables === c.id}
              onPress={() => add.mutate(c.id)}
            />
          </View>
        </View>
      ))}
      <Actions>
        <Button kind="neutral" icon="web" label={t("settings.add")} onPress={onConnect} />
      </Actions>
      <Note>{t("onTheWeb")}</Note>
    </>
  );
}

export function HomePeople({ home }: { home: ConnectedHome }) {
  const t = useTranslations("shared.homes");
  const ts = useTranslations("shared.pages.share");
  const theme = useTheme();
  const failure = useFailure();
  const ask = useAsk();
  const own = home.role === "own";
  // Only who made the home says who manages it.
  const roles = HOME_ROLES.filter((r) => own || r !== "manage").map((value) => ({
    value,
    label: t(`roles.${value}.name`),
    note: t(`roles.${value}.about`),
  }));
  const found = useHomeShares(home.id);
  const share = useShareHome(home.id);
  const stop = useStopSharingHome(home.id);
  const [who, setWho] = useState<string | null>(null);
  const [role, setRole] = useState<GivenRole>("command");
  if (!found.data)
    return found.isError ? <Notice tone="danger">{failure(found.error)}</Notice> : <SkeletonRows />;
  const { shares, candidates } = found.data;
  const chosen = candidates.find((c) => idOf(c) === who);
  const failed = share.error ?? stop.error;
  const mark = (one: (typeof candidates)[number] | (typeof shares)[number]) =>
    one.workspace_id ? (
      <Icon name="people" color={theme.accent} size={24} />
    ) : (
      <Face name={one.name} look={one.avatar} size={28} />
    );
  return (
    <>
      <Note>{t("people.about")}</Note>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {candidates.length > 0 ? (
        <>
          <Pick
            titled
            label={ts("with")}
            options={candidates.map((c) => ({
              value: idOf(c),
              label: c.name,
              mark: mark(c),
              ...(c.workspace_id && { note: ts("whole") }),
            }))}
            chosen={chosen ? [idOf(chosen)] : []}
            onChange={([one]) => setWho(one ?? null)}
          />
          <Pick
            titled
            label={ts("right")}
            options={roles}
            chosen={[role]}
            onChange={([one]) => isGiven(one) && setRole(one)}
          />
          <Actions end>
            <Button
              label={t("people.letIn")}
              disabled={!chosen}
              busy={share.isPending}
              onPress={() =>
                chosen &&
                share.mutate(
                  { user_id: chosen.user_id, workspace_id: chosen.workspace_id, role },
                  { onSuccess: () => setWho(null) },
                )
              }
            />
          </Actions>
        </>
      ) : (
        shares.length === 0 && <Note strong>{t("people.alone")}</Note>
      )}
      {shares.map((s) => {
        const fixed = s.role === "manage" && !own;
        return (
          <View key={s.id} style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
            <View style={styles.line}>
              {mark(s)}
              <View style={styles.said}>
                <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                  {s.name}
                </Text>
                {s.workspace_id && <Note>{ts("whole")}</Note>}
                {fixed && <Note>{t("roles.manage.name")}</Note>}
              </View>
              {!fixed && (
                <IconButton
                  icon="close"
                  label={ts("stop", { name: s.name })}
                  disabled={stop.isPending}
                  onPress={() => ask("homeShare", s.name, () => stop.mutate(s.id))}
                />
              )}
            </View>
            {!fixed && (
              <Pick
                label={ts("right")}
                options={roles}
                chosen={[s.role]}
                onChange={([one]) =>
                  isGiven(one) &&
                  share.mutate({ user_id: s.user_id, workspace_id: s.workspace_id, role: one })
                }
              />
            )}
          </View>
        );
      })}
    </>
  );
}

export function ThisHome({ home, onGone }: { home: ConnectedHome; onGone: () => void }) {
  const t = useTranslations("shared.homes");
  const tp = useTranslations("shared.pages");
  const failure = useFailure();
  const ask = useAsk();
  const rename = useRenameHome(home.id);
  const remove = useDeleteHome(home.id);
  const leave = useLeaveHome(home.id);
  const [name, setName] = useState(home.name);
  const failed = rename.error ?? remove.error ?? leave.error;
  const own = home.role === "own";
  return (
    <>
      {home.owner && <Note strong>{t("settings.of", { name: home.owner })}</Note>}
      {isGiven(home.role) && <Note>{t(`roles.${home.role}.about`)}</Note>}
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {mayIn(home, "manage") && (
        <>
          <Field label={t("settings.name")} maxLength={80} value={name} onChangeText={setName} />
          <Actions end>
            <Button
              label={tp("save")}
              disabled={!name.trim() || name.trim() === home.name}
              busy={rename.isPending}
              onPress={() => rename.mutate(name)}
            />
          </Actions>
        </>
      )}
      <Note>{t(own ? "settings.deleteAbout" : "settings.leaveAbout")}</Note>
      <Actions>
        {own ? (
          <Button
            kind="danger"
            label={t("settings.delete")}
            busy={remove.isPending}
            onPress={() => ask("home", home.name, () => remove.mutate(undefined, { onSuccess: onGone }))}
          />
        ) : (
          <Button
            kind="neutral"
            label={t("settings.leave")}
            busy={leave.isPending}
            onPress={() => ask("homeLeave", home.name, () => leave.mutate(undefined, { onSuccess: onGone }))}
          />
        )}
      </Actions>
    </>
  );
}

/** Another home: its name, then its systems. */
export function NewHome({ onDone }: { onDone: (id?: string) => void }) {
  const t = useTranslations("shared.homes.settings");
  const tp = useTranslations("shared.pages");
  const failure = useFailure();
  const create = useCreateHome();
  const [name, setName] = useState("");
  return (
    <View style={styles.form}>
      <Field
        label={t("name")}
        placeholder={t("nameExample")}
        maxLength={80}
        autoFocus
        value={name}
        onChangeText={setName}
      />
      {create.isError && <Notice tone="danger">{failure(create.error)}</Notice>}
      <Actions end>
        <Button kind="neutral" label={tp("cancel")} onPress={() => onDone()} />
        <Button
          label={t("create")}
          disabled={!name.trim()}
          busy={create.isPending}
          onPress={() => create.mutate(name, { onSuccess: (home) => onDone(home.id) })}
        />
      </Actions>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: 1, borderRadius: 16, padding: 12, gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  form: { alignSelf: "stretch", gap: 12 },
});
