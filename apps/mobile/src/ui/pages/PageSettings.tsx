/** Everything a page can be told (ADR-0285): how it looks, the data its widgets share, what it was before, and who sees it, as on the web. */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useTranslations } from "use-intl";
import { MOST_VALUES } from "@bragnan/client/values";
import { isOwn, type Page } from "@/pages";
import { useDeleteValue, useMyValues, useSaveValue, type PageValue } from "@/values";
import { Icon } from "../icons";
import { Actions, Badge, Button, IconButton, Note, Notice, Screen } from "../kit";
import { FromMenu, ListMenu, useWayBack } from "../ListMenu";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { ReadingOf } from "./ApiFields";
import { Refused, usePageData, useWriteValue } from "./data";
import { History } from "./History";
import { PageForm } from "./PageForm";
import { SharePage } from "./SharePage";
import { kindIcon, ValueForm } from "./ValueForm";

const TABS = { looks: "pencil", data: "data", history: "history", sharing: "share" } as const;
export type PageTab = keyof typeof TABS;

export function PageSettings({
  page,
  tab: first,
  onClose,
}: {
  page: Page;
  /** Where it opens: on the list of them without it. */
  tab?: PageTab;
  onClose: () => void;
}) {
  const t = useTranslations("shared.pages");
  const [tab, setTab] = useState<PageTab | null>(first ?? null);
  const [open, setOpen] = useState<PageValue | "new" | null>(null);
  useWayBack(open ? () => setOpen(null) : tab ? () => setTab(null) : onClose);
  if (open)
    return (
      <>
        <Stack.Screen
          options={{ title: t(open === "new" ? "data.new" : "data.change"), headerRight: undefined }}
        />
        <ValueForm value={open === "new" ? undefined : open} page={page.id} onClose={() => setOpen(null)} />
      </>
    );
  const tabs = (Object.keys(TABS) as PageTab[]).filter((id) => id !== "sharing" || isOwn(page));
  const head = {
    title: t("settings.title"),
    headerRight: () => <Button kind="plain" label={t("done")} onPress={onClose} />,
  };
  if (!tab)
    return (
      <Screen>
        <Stack.Screen options={head} />
        <ListMenu
          label={t("settings.title")}
          pages={tabs.map((id) => ({ id, label: t(`settings.tabs.${id}`), icon: TABS[id] }))}
          onOpen={setTab}
        />
      </Screen>
    );
  return (
    <View style={styles.all}>
      <Stack.Screen options={head} />
      <FromMenu label={t("settings.title")} name={t(`settings.tabs.${tab}`)} onBack={() => setTab(null)} />
      {tab === "looks" && <PageForm page={page} onClose={onClose} onSaved={onClose} />}
      {tab === "data" && <DataOfPage page={page} onOpen={setOpen} />}
      {tab === "history" && <History page={page} />}
      {tab === "sharing" && <SharePage page={page} />}
    </View>
  );
}

/** The data the widgets of a page share: what each is worth, where it comes from, and what to do with it. */
function DataOfPage({ page, onOpen }: { page: Page; onOpen: (value: PageValue | "new") => void }) {
  const t = useTranslations("shared.pages.data");
  const own = isOwn(page);
  const here = usePageData().values;
  const mine = useMyValues(own).data ?? [];
  const elsewhere = mine.filter((v) => !here.some((h) => h.id === v.id));
  const remove = useDeleteValue();
  const save = useSaveValue();
  const full = mine.length >= MOST_VALUES;
  const one = (v: PageValue, there: boolean) => (
    <Value
      key={v.id}
      value={v}
      own={own}
      onEdit={() => onOpen(v)}
      onRemove={() => remove.mutate(v.id)}
      adding={save.isPending && save.variables?.id === v.id}
      onHere={
        there ? undefined : () => save.mutate({ id: v.id, everywhere: false, pages: [...v.pages, page.id] })
      }
    />
  );
  return (
    <Screen>
      <Note>{own ? t("intro") : t("introSeen")}</Note>
      <Refused error={remove.error ?? save.error} />
      {here.length === 0 && <Note strong>{t("none")}</Note>}
      {here.map((v) => one(v, true))}
      {own && (
        <Actions>
          <Button kind="light" icon="plus" label={t("new")} disabled={full} onPress={() => onOpen("new")} />
        </Actions>
      )}
      {own && full && <Note>{t("full", { max: MOST_VALUES })}</Note>}
      {elsewhere.length > 0 && <Note strong>{t("elsewhere")}</Note>}
      {elsewhere.map((v) => one(v, false))}
    </Screen>
  );
}

function Value({
  value,
  own,
  adding,
  onHere,
  onEdit,
  onRemove,
}: {
  value: PageValue;
  own: boolean;
  adding: boolean;
  /** It is not on this page: puts it there. */
  onHere?: () => void;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const t = useTranslations("shared.pages.data");
  const tp = useTranslations("shared.pages");
  const theme = useTheme();
  const write = useWriteValue();
  const name = value.label;
  const sure = () =>
    Alert.alert(
      tp("sure.pageValue.title", { name }),
      tp("sure.pageValue.what", { count: value.used_on.length }),
      [
        { text: tp("cancel"), style: "cancel" },
        { text: tp("sure.pageValue.do"), style: "destructive", onPress: onRemove },
      ],
    );
  return (
    <View style={[styles.card, { backgroundColor: theme.surface, borderColor: theme.line }]}>
      <View style={styles.line}>
        <Icon name={kindIcon(value.kind)} color={theme.accent} size={20} />
        <View style={styles.said}>
          <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
            {name}
          </Text>
          <Note>{write(value) ?? t("nothing")}</Note>
          {own && (
            <Note>{`{{${value.name}}} · ${value.everywhere ? t("onEvery") : t("onSome", { count: value.pages.length })}`}</Note>
          )}
        </View>
        <View style={styles.side}>
          {value.source && <Badge tone="muted">{value.reading ? t("api.badge") : t("workedOut")}</Badge>}
          {own && (
            <View style={styles.ways}>
              <IconButton icon="pencil" label={t("edit", { name })} onPress={onEdit} />
              <IconButton icon="trash" tone="danger" label={t("delete", { name })} onPress={sure} />
            </View>
          )}
        </View>
      </View>
      {value.problem && <Notice>{t(`problem.${value.problem}`)}</Notice>}
      {value.reading && <ReadingOf value={value} always />}
      {own && onHere && <Button small kind="light" label={t("here")} busy={adding} onPress={onHere} />}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { flex: 1 },
  card: { borderWidth: 1, borderRadius: 16, padding: 12, gap: 8 },
  line: { flexDirection: "row", alignItems: "flex-start", gap: 10 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 16, lineHeight: 22, fontWeight: "600" },
  side: { alignItems: "flex-end", gap: 2 },
  ways: { flexDirection: "row", alignItems: "center" },
});
