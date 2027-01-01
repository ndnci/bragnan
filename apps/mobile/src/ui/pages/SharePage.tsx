/** Who sees a page: people and spaces of this Bragnan, and anyone on the web (ADR-0270), as on the web. */
import { useState } from "react";
import { Alert, Linking, Share, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { forVisitors } from "@bragnan/client/pages";
import type { Schemas } from "@bragnan/sdk";
import {
  usePageShares,
  usePageDomains,
  usePublicPages,
  usePublish,
  useSharePage,
  useStopSharing,
  useUnpublish,
  useWebHere,
  type Page,
  type PageTile,
} from "@/pages";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Button, Field, IconButton, Note, Notice, Screen, Toggle } from "../kit";
import { Pick, PickDate } from "../Pick";
import { Segments } from "../Segments";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { iconOf, useTileName } from "./looks";

type PublicPage = Schemas["PublicPage"];
const idOf = (one: { user_id?: string | null; workspace_id?: string | null }) =>
  (one.workspace_id ?? one.user_id)!;

export function SharePage({ page }: { page: Page }) {
  const t = useTranslations("shared.pages.share");
  const here = useWebHere();
  const web = here || page.on_the_web;
  const [where, setWhere] = useState<"people" | "web">("people");
  return (
    <Screen>
      {web && (
        <Segments
          label={t("where")}
          value={where}
          onChange={setWhere}
          options={[
            { value: "people", label: t("people") },
            { value: "web", label: t("web") },
          ]}
        />
      )}
      {web && where === "web" ? <OnTheWeb page={page} here={here} /> : <People page={page} />}
    </Screen>
  );
}

function useRights() {
  const t = useTranslations("shared.pages.share.rights");
  return (["see", "change"] as const).map((value) => ({
    value,
    label: t(`${value}.name`),
    note: t(`${value}.about`),
  }));
}

function People({ page }: { page: Page }) {
  const t = useTranslations("shared.pages.share");
  const tp = useTranslations("shared.pages");
  const theme = useTheme();
  const failure = useFailure();
  const rights = useRights();
  const found = usePageShares(page.id);
  const share = useSharePage(page.id);
  const stop = useStopSharing(page.id);
  const [who, setWho] = useState<string | null>(null);
  const [right, setRight] = useState("see");
  const failed = found.error ?? share.error ?? stop.error;
  if (!found.data)
    return found.isError ? <Notice tone="danger">{failure(found.error)}</Notice> : <SkeletonRows />;
  const { shares, candidates } = found.data;
  const chosen = candidates.find((c) => idOf(c) === who);
  return (
    <>
      <Note>{t("intro")}</Note>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {candidates.length > 0 ? (
        <>
          <Pick
            titled
            label={t("with")}
            options={candidates.map((c) => ({
              value: idOf(c),
              label: c.name,
              ...(c.workspace_id && { note: t("whole") }),
            }))}
            chosen={chosen ? [idOf(chosen)] : []}
            onChange={([one]) => setWho(one ?? null)}
          />
          <Pick
            titled
            label={t("right")}
            options={rights}
            chosen={[right]}
            onChange={([one]) => setRight(one ?? "see")}
          />
          <Actions end>
            <Button
              label={t("open")}
              disabled={!chosen}
              busy={share.isPending}
              onPress={() =>
                chosen &&
                share.mutate(
                  {
                    user_id: chosen.user_id,
                    workspace_id: chosen.workspace_id,
                    can_change: right === "change",
                  },
                  { onSuccess: () => setWho(null) },
                )
              }
            />
          </Actions>
        </>
      ) : (
        shares.length === 0 && (
          <Note strong>
            {t("alone")}. {t("aloneBody")}
          </Note>
        )
      )}
      {shares.map((s) => (
        <View key={s.id} style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <View style={styles.line}>
            <Icon name={s.workspace_id ? "people" : "person"} color={theme.accent} size={20} />
            <View style={styles.said}>
              <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                {s.name}
              </Text>
              {s.workspace_id && <Note>{t("whole")}</Note>}
            </View>
            <IconButton
              icon="close"
              label={t("stop", { name: s.name })}
              disabled={stop.isPending}
              onPress={() =>
                Alert.alert(tp("sure.pageShare.title", { name: s.name }), tp("sure.pageShare.what"), [
                  { text: tp("cancel"), style: "cancel" },
                  {
                    text: tp("sure.pageShare.do"),
                    style: "destructive",
                    onPress: () => stop.mutate(s.id),
                  },
                ])
              }
            />
          </View>
          <Pick
            label={t("right")}
            options={rights}
            chosen={[s.can_change ? "change" : "see"]}
            onChange={([one]) =>
              share.mutate({
                user_id: s.user_id,
                workspace_id: s.workspace_id,
                can_change: one === "change",
              })
            }
          />
        </View>
      ))}
    </>
  );
}

function OnTheWeb({ page, here }: { page: Page; here: boolean }) {
  const failure = useFailure();
  const pages = usePublicPages();
  const domains = usePageDomains();
  if (!pages.data || domains.isPending)
    return pages.isError ? <Notice tone="danger">{failure(pages.error)}</Notice> : <SkeletonRows />;
  const there = pages.data.find((p) => p.page_id === page.id);
  return (
    <WebSettings
      key={there?.updated_at ?? "new"}
      page={page}
      here={here}
      there={there}
      domains={domains.data ?? []}
    />
  );
}

/** The day of an instant on this phone, `YYYY-MM-DD`. */
function dayOf(iso: string): string {
  const d = new Date(iso);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** The page has no domain of its own. */
const ORDINARY = "ordinary";

function WebSettings({
  page,
  here,
  there,
  domains,
}: {
  page: Page;
  here: boolean;
  there: PublicPage | undefined;
  domains: Schemas["PageDomain"][];
}) {
  const t = useTranslations("shared.pages.public");
  const tw = useTranslations("shared.pages.web");
  const tp = useTranslations("shared.pages");
  const theme = useTheme();
  const format = useFormatter();
  const failure = useFailure();
  const put = usePublish(page.id);
  const remove = useUnpublish();
  const lastDay = there?.expires_at ? dayOf(there.expires_at) : "";
  const [follows, setFollows] = useState(there?.follows ?? false);
  const [locked, setLocked] = useState(there?.locked ?? false);
  const [password, setPassword] = useState("");
  const [listed, setListed] = useState(there?.listed ?? false);
  const [until, setUntil] = useState(lastDay);
  const [domain, setDomain] = useState(there?.domain_id ?? ORDINARY);
  const { seen, kept } = forVisitors(page.tiles);
  const same =
    !!there &&
    !there.outdated &&
    follows === there.follows &&
    locked === there.locked &&
    listed === there.listed &&
    until === lastDay &&
    domain === (there.domain_id ?? ORDINARY) &&
    !password;
  const why = !here
    ? t("off")
    : seen.length === 0
      ? t("nothing")
      : same
        ? null
        : locked && !there?.locked && !password
          ? tw("needsPassword")
          : null;
  const medium = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });
  const failed = put.error ?? remove.error;
  return (
    <>
      {there ? (
        <View style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <Text selectable accessibilityLabel={tw("address")} style={[styles.url, { color: theme.text }]}>
            {there.url}
          </Text>
          <Note>
            {[
              tw("facts", { since: medium(there.created_at), opened: there.opened }),
              there.expires_at && t("until", { day: medium(there.expires_at) }),
            ]
              .filter(Boolean)
              .join(" · ")}
          </Note>
          <Actions>
            <Button
              small
              kind="neutral"
              icon="link"
              label={tp("share.menu")}
              onPress={() => void Share.share({ message: there.url }).catch(() => undefined)}
            />
            <Button
              small
              kind="neutral"
              icon="web"
              label={tw("see")}
              onPress={() => void Linking.openURL(there.url).catch(() => undefined)}
            />
          </Actions>
        </View>
      ) : (
        <Note>{t("intro")}</Note>
      )}
      {there?.outdated && (
        <Notice>
          {tw("outdated")}. {t("outdatedBody", { day: medium(there.updated_at) })}
        </Notice>
      )}
      <View style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
        <Text style={[styles.name, { color: theme.text }]}>{t("seen")}</Text>
        {page.picture && !page.picture.gone && <Note>{t("behind")}</Note>}
        {seen.length ? <Names tiles={seen} /> : <Note>{t("nothing")}</Note>}
        {kept.length > 0 && (
          <>
            <Text style={[styles.name, { color: theme.text }]}>{t("kept")}</Text>
            <Note>{t("keptAbout")}</Note>
            <Names tiles={kept} />
          </>
        )}
      </View>
      {there?.domain && !there.domain_reached && (
        <Notice>
          {there.domain}. {t("domainLost")}
        </Notice>
      )}
      {domains.length > 0 ? (
        <>
          <Pick
            titled
            label={t("domain")}
            options={[
              { value: ORDINARY, label: t("ordinary"), note: t("ordinaryHint") },
              // One where another page is cannot be chosen: it is said rather than hidden.
              ...domains.map((d) => {
                const other = d.taken && d.page_id !== page.id;
                return {
                  value: d.id,
                  label: d.domain,
                  ...(other && { note: t("domainTaken"), disabled: true }),
                };
              }),
            ]}
            chosen={[domain]}
            onChange={([one]) => setDomain(one ?? ORDINARY)}
          />
          <Note>{t("domainHint")}</Note>
        </>
      ) : (
        <Note>{t("domainNone")}</Note>
      )}
      <Choice name={t("follows")} about={t("followsHint")} value={follows} onChange={setFollows} />
      <Choice name={tw("locked")} about={tw("lockedHint")} value={locked} onChange={setLocked} />
      {locked && (
        <>
          <Field
            label={there?.locked ? tw("newPassword") : tw("password")}
            value={password}
            secureTextEntry
            autoCapitalize="none"
            autoComplete="off"
            maxLength={128}
            onChangeText={setPassword}
          />
          <Note>{there?.locked ? tw("newPasswordHint") : tw("passwordHint")}</Note>
        </>
      )}
      <Choice
        name={t("listed")}
        about={locked ? t("listedLocked") : t("listedHint")}
        value={listed && !locked}
        disabled={locked}
        onChange={setListed}
      />
      <PickDate label={t("ends")} value={until} onChange={setUntil} />
      <Note>{t("endsHint")}</Note>
      {until !== "" && <Button kind="plain" label={t("noEnd")} onPress={() => setUntil("")} />}
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {why && <Note>{why}</Note>}
      <Actions>
        {there && (
          <Button
            kind="danger"
            label={tw("remove")}
            busy={remove.isPending}
            onPress={() =>
              Alert.alert(tp("sure.publicPage.title", { name: page.name }), tp("sure.publicPage.what"), [
                { text: tp("cancel"), style: "cancel" },
                {
                  text: tp("sure.publicPage.do"),
                  style: "destructive",
                  onPress: () => remove.mutate(page.id),
                },
              ])
            }
          />
        )}
        <Button
          label={!there ? tw("put") : there.outdated ? t("update") : tp("save")}
          disabled={same || why !== null}
          busy={put.isPending}
          onPress={() =>
            put.mutate({
              follows,
              locked,
              listed: listed && !locked,
              password: locked && password ? password : null,
              // The whole of the last day.
              expires_at: until ? new Date(`${until}T23:59:00`).toISOString() : null,
              domain_id: domain === ORDINARY ? null : domain,
            })
          }
        />
      </Actions>
    </>
  );
}

function Choice({
  name,
  about,
  value,
  disabled,
  onChange,
}: {
  name: string;
  about: string;
  value: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  const theme = useTheme();
  return (
    <View style={styles.line}>
      <View style={styles.said}>
        <Text style={[styles.name, { color: theme.text }]}>{name}</Text>
        <Note>{about}</Note>
      </View>
      <Toggle label={name} value={value} disabled={disabled} onChange={onChange} />
    </View>
  );
}

function Names({ tiles }: { tiles: PageTile[] }) {
  const theme = useTheme();
  const name = useTileName();
  return (
    <View style={styles.names}>
      {tiles.map((tile) => (
        <View key={tile.id} style={[styles.tile, { borderColor: theme.line }]}>
          <Icon name={iconOf(tile.kind)} color={theme.accent} size={15} />
          <Text numberOfLines={1} style={[styles.small, { color: theme.text }]}>
            {name(tile)}
          </Text>
        </View>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: 1, borderRadius: 16, padding: 12, gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  url: { fontSize: 14, lineHeight: 20 },
  names: { flexDirection: "row", flexWrap: "wrap", gap: 6 },
  tile: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    maxWidth: "100%",
    borderWidth: 1,
    borderRadius: 10,
    paddingHorizontal: 8,
    paddingVertical: 4,
  },
  small: { flexShrink: 1, fontSize: 13, lineHeight: 18 },
});
