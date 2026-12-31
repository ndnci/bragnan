/**
 * The person's files, as on the web: folders, favorites and the trash, a search, and for each file what can be done with
 * it. A file opens in another app of the phone.
 */
import { useCallback, useDeferredValue, useState } from "react";
import { BackHandler, Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { useFocusEffect, useLocalSearchParams, useRouter } from "expo-router";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { isEditable, MAX_EDIT_BYTES } from "@bragnan/client/edit";
import { inUnit } from "@bragnan/client/measure";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { forget, pickFiles, uploadFile } from "@/attach";
import { openFile } from "@/native";
import { useApi, useApp } from "@/state";
import { MenuSheet, type Answer } from "@/ui/AnswerMenu";
import { useFailure } from "@/ui/failure";
import { FileMark } from "@/ui/FileMark";
import { FilesTo, type Going } from "@/ui/FilesTo";
import { Icon } from "@/ui/icons";
import { Actions, Badge, Button, Field, IconButton, Note, Notice } from "@/ui/kit";
import { Segments } from "@/ui/Segments";
import { Sheet } from "@/ui/Sheet";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text, TextInput } from "@/ui/Text";

type Entry = Schemas["FileEntry"];
type Folder = Schemas["Folder"];
const VIEWS = ["all", "recent", "favorites", "trash"] as const;
type Shown = (typeof VIEWS)[number];
type Way = "notes" | "edit" | "move" | "copy" | "favorite" | "trash" | "restore";

const byAssistant = (f: Entry) =>
  ["agent", "created"].includes((f.provenance as { source?: string } | null)?.source ?? "");

export default function Files() {
  const t = useTranslations("files");
  const ts = useTranslations("shared.files");
  const te = useTranslations("shared.files.explorer");
  const tc = useTranslations("common");
  const failure = useFailure();
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance, session } = useApp();
  const qc = useQueryClient();
  const router = useRouter();
  const [view, setView] = useState<Shown>("all");
  const [here, setHere] = useState<string | null>(null);
  const [words, setWords] = useState("");
  // A widget of a page leads to a folder: each press goes there, wherever this screen was left.
  const { folder: wanted, asked: press } = useLocalSearchParams<{ folder?: string; asked?: string }>();
  const [followed, setFollowed] = useState<string>();
  if (press && press !== followed) {
    setFollowed(press);
    setView("all");
    setHere(wanted || null);
    setWords("");
  }
  const q = useDeferredValue(words.trim());
  const [note, setNote] = useState<{ text: string; tone: "danger" | "ok" }>();
  const [asked, setAsked] = useState<{ file: Entry } | { folder: Folder }>();
  const [going, setGoing] = useState<Going>();
  const [naming, setNaming] = useState(false);
  const [folderName, setFolderName] = useState("");
  const [pulled, setPulled] = useState(false);
  const query =
    view === "favorites"
      ? { favorites: true }
      : view === "recent"
        ? { recent: true }
        : view === "trash"
          ? { trash: true }
          : q
            ? { q }
            : { folder_id: here };
  const listing = useQuery({
    queryKey: ["files", instance?.id, query],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query } })),
    placeholderData: (before) => before,
    refetchInterval: LIVE_REREAD_MS,
  });
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const commented = me.data?.features?.includes("linked_notes") ?? false;
  const refresh = () => qc.invalidateQueries({ queryKey: ["files"] });
  const wrong = (e: unknown) => setNote({ text: failure(e), tone: "danger" });
  const send = useMutation({
    mutationFn: async () => {
      const files = session ? await pickFiles() : [];
      try {
        for (const file of files) await uploadFile(session!, file, { folder: here });
      } finally {
        forget(files);
      }
      return files.map((f) => f.name).join(", ");
    },
    onSuccess: (name) => {
      if (name) setNote({ text: t("uploaded", { name }), tone: "ok" });
    },
    onSettled: refresh,
    onError: wrong,
  });
  const open = useMutation({
    mutationFn: (f: { id: string; name: string }) =>
      session ? openFile(session, f.id, f.name) : Promise.resolve(),
    onError: wrong,
  });
  const create = useMutation({
    mutationFn: (name: string) =>
      unwrap(api.POST("/api/v1/folders", { body: { name, parent_id: here ?? undefined } })),
    onSuccess: () => {
      setNaming(false);
      setFolderName("");
      void refresh();
    },
  });
  const change = useMutation({
    mutationFn: async ({ of, way }: { of: Entry | Folder; way: "favorite" | "trash" | "restore" }) => {
      const params = { params: { path: { id: of.id } } };
      const favorite = { ...params, body: { favorite: !of.favorite } };
      const folder = !("mime" in of);
      if (way === "favorite")
        await (folder
          ? unwrap(api.PUT("/api/v1/folders/{id}/favorite", favorite))
          : unwrap(api.PUT("/api/v1/files/{id}/favorite", favorite)));
      else if (way === "trash")
        await (folder
          ? unwrap(api.DELETE("/api/v1/folders/{id}", params))
          : unwrap(api.DELETE("/api/v1/files/{id}", params)));
      else
        await (folder
          ? unwrap(api.POST("/api/v1/folders/{id}/restore", params))
          : unwrap(api.POST("/api/v1/files/{id}/restore", params)));
    },
    onSuccess: (_, { way }) => {
      if (way === "trash") setNote({ text: ts("trashed"), tone: "ok" });
      void refresh();
    },
    onError: wrong,
  });
  const folders = listing.data?.folders ?? [];
  const files = listing.data?.files ?? [];
  const inFolder = view === "all" && !q;
  const path = [...(listing.data?.path ?? []), ...(listing.data?.folder ? [listing.data.folder] : [])];

  const goTo = useCallback((folder: string | null) => {
    setNote(undefined);
    setHere(folder);
  }, []);
  // The way back of the phone goes up one folder first, as in the files of the phone itself.
  const inside = inFolder && here !== null;
  const above = path.at(-2)?.id ?? null;
  useFocusEffect(
    useCallback(() => {
      if (!inside) return;
      const back = BackHandler.addEventListener("hardwareBackPress", () => {
        goTo(above);
        return true;
      });
      return () => back.remove();
    }, [inside, above, goTo]),
  );

  /** What is done to a file and to a folder alike. */
  const commonWays = (f: Entry | Folder): (Answer<Way> | false)[] => [
    f.can_edit && { value: "move", icon: "folderMove", name: te("moveTo") },
    f.can_edit && { value: "copy", icon: "copy", name: te("copyTo") },
    {
      value: "favorite",
      icon: "star",
      name: ts(f.favorite ? "unfavoriteNamed" : "favoriteNamed", { name: f.name }),
    },
    f.can_edit && { value: "trash", icon: "trash", name: ts("trashNamed", { name: f.name }) },
  ];
  const waysOf = (one: { file: Entry } | { folder: Folder }): Answer<Way>[] => {
    const f = "file" in one ? one.file : one.folder;
    if (f.deleted_at)
      return f.can_edit
        ? [{ value: "restore", icon: "restore", name: ts("restoreNamed", { name: f.name }) }]
        : [];
    if ("folder" in one) return commonWays(f).filter((w) => w !== false);
    const { file } = one;
    const clean = file.scan_status !== "infected";
    const ways: (Answer<Way> | false)[] = [
      commented && clean && { value: "notes", icon: "message", name: t("notesNamed", { name: f.name }) },
      f.can_edit &&
        clean &&
        isEditable(file.mime) &&
        file.size <= MAX_EDIT_BYTES && {
          value: "edit",
          icon: "pencil",
          name: t("editNamed", { name: f.name }),
        },
      ...commonWays(f),
    ];
    return ways.filter((w) => w !== false);
  };
  const doIt = (one: { file: Entry } | { folder: Folder }, way: Way) => {
    const of = "file" in one ? one.file : one.folder;
    setNote(undefined);
    if (way === "notes") router.push({ pathname: "/file/notes/[id]", params: { id: of.id } });
    else if (way === "edit") router.push({ pathname: "/file/[id]", params: { id: of.id } });
    else if (way === "move" || way === "copy")
      setGoing({ how: way, id: of.id, name: of.name, folder: "folder" in one });
    else change.mutate({ of, way });
  };
  const more = (one: { file: Entry } | { folder: Folder }) => {
    const of = "file" in one ? one.file : one.folder;
    return (
      waysOf(one).length > 0 && (
        <IconButton
          icon="more"
          label={ts("waysOf", { name: of.name })}
          busy={change.isPending && change.variables.of.id === of.id}
          onPress={() => setAsked(one)}
        />
      )
    );
  };

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      keyboardShouldPersistTaps="handled"
      refreshControl={
        <RefreshControl
          refreshing={pulled}
          onRefresh={() => {
            setPulled(true);
            void refresh().finally(() => setPulled(false));
          }}
        />
      }
    >
      <Segments
        label={ts("views.label")}
        value={view}
        onChange={(v) => {
          setView(v);
          setNote(undefined);
        }}
        options={VIEWS.map((v) => ({ value: v, label: ts(`views.${v}`) }))}
      />
      {view === "all" && (
        <View style={[styles.search, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <Icon name="search" color={theme.muted} size={18} />
          <TextInput
            value={words}
            onChangeText={setWords}
            placeholder={ts("search")}
            accessibilityLabel={ts("search")}
            placeholderTextColor={theme.muted}
            returnKeyType="search"
            style={[styles.words, { color: theme.text }]}
          />
        </View>
      )}
      {inFolder && (
        <Actions end>
          <Button
            small
            kind="neutral"
            icon="folderPlus"
            label={ts("newFolder")}
            onPress={() => {
              create.reset();
              setNaming(true);
            }}
          />
          <Button
            small
            icon="attach"
            label={t("upload")}
            busy={send.isPending}
            onPress={() => send.mutate()}
          />
        </Actions>
      )}
      {note && <Notice tone={note.tone}>{note.text}</Notice>}
      {listing.isError && <Notice tone="danger">{failure(listing.error)}</Notice>}
      {inFolder && path.length > 0 && (
        <View accessibilityLabel={ts("path")} style={styles.path}>
          {[{ id: null, name: t("root") }, ...path].map((p, i) => {
            const last = i === path.length;
            return (
              <View key={p.id} style={styles.crumb}>
                {i > 0 && <Text style={{ color: theme.muted }}>›</Text>}
                <Pressable
                  accessibilityRole="button"
                  accessibilityState={{ selected: last }}
                  disabled={last}
                  hitSlop={10}
                  onPress={() => goTo(p.id)}
                  style={styles.step}
                >
                  <Text numberOfLines={1} style={[styles.place, { color: last ? theme.text : theme.accent }]}>
                    {p.name}
                  </Text>
                </Pressable>
              </View>
            );
          })}
        </View>
      )}
      {folders.map((f) => (
        <View key={f.id} style={[styles.line, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={f.name}
            disabled={view === "trash"}
            onPress={() => {
              setWords("");
              setView("all");
              goTo(f.id);
            }}
            style={styles.opens}
          >
            <Icon name="files" color={theme.accent} />
            <Text style={[styles.name, styles.grow, { color: theme.text }]} numberOfLines={1}>
              {f.name}
            </Text>
            {f.favorite && <Icon name="star" color={theme.warn} size={16} />}
          </Pressable>
          {more({ folder: f })}
        </View>
      ))}
      {files.map((f) => {
        const size = inUnit(f.size);
        return (
          <View key={f.id} style={[styles.line, { borderColor: theme.line, backgroundColor: theme.surface }]}>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t("open", { name: f.name })}
              accessibilityState={{ busy: open.isPending && open.variables.id === f.id }}
              // What a scan flagged cannot be opened, as on the web.
              disabled={f.scan_status === "infected" || !!f.deleted_at}
              onPress={() => open.mutate({ id: f.id, name: f.name })}
              style={styles.opens}
            >
              <FileMark mime={f.mime} />
              <View style={styles.grow}>
                <Text style={[styles.name, { color: theme.text }]} numberOfLines={1}>
                  {f.name}
                </Text>
                <Note>
                  {f.deleted_at
                    ? ts("deletedOn", {
                        date: format.dateTime(new Date(f.deleted_at), { dateStyle: "medium" }),
                      })
                    : t("size", {
                        size: format.number(size.value, {
                          style: "unit",
                          unit: size.unit,
                          maximumFractionDigits: 1,
                        }),
                        date: format.dateTime(new Date(f.updated_at), { dateStyle: "medium" }),
                      })}
                </Note>
                {(byAssistant(f) || f.scan_status === "infected" || f.scan_status === "pending") && (
                  <View style={styles.marks}>
                    {byAssistant(f) && <Badge tone="accent">{ts("byAgent")}</Badge>}
                    {(f.scan_status === "infected" || f.scan_status === "pending") && (
                      <Badge tone={f.scan_status === "infected" ? "danger" : "warn"}>
                        {ts(`scan.${f.scan_status}`)}
                      </Badge>
                    )}
                  </View>
                )}
                {f.scan_status === "infected" && <Note>{ts("scanInfo.infected")}</Note>}
              </View>
              {f.favorite && <Icon name="star" color={theme.warn} size={16} />}
            </Pressable>
            {more({ file: f })}
          </View>
        );
      })}
      {listing.data && !listing.isPlaceholderData && folders.length + files.length === 0 && (
        <Note>
          {view === "favorites"
            ? ts("emptyFavorites")
            : view === "trash"
              ? ts("emptyTrash")
              : view === "recent"
                ? te("noRecent")
                : q
                  ? ts("noMatch")
                  : t("empty")}
        </Note>
      )}
      {listing.isLoading && <SkeletonRows />}
      <MenuSheet
        open={!!asked}
        title={asked ? ("file" in asked ? asked.file : asked.folder).name : ""}
        groups={[{ answers: asked ? waysOf(asked) : [] }]}
        onClose={() => setAsked(undefined)}
        onPick={(way) => asked && doIt(asked, way)}
      />
      <FilesTo
        going={going}
        onClose={() => setGoing(undefined)}
        onDone={(text) => {
          setGoing(undefined);
          setNote({ text, tone: "ok" });
          void refresh();
        }}
      />
      <Sheet open={naming} title={ts("newFolder")} close={tc("cancel")} onClose={() => setNaming(false)}>
        <Field
          label={ts("folderName")}
          value={folderName}
          onChangeText={setFolderName}
          maxLength={200}
          autoFocus
          returnKeyType="done"
          onSubmitEditing={() => folderName.trim() && create.mutate(folderName.trim())}
        />
        {create.error && <Notice tone="danger">{failure(create.error)}</Notice>}
        <Actions end>
          <Button
            label={ts("create")}
            busy={create.isPending}
            disabled={!folderName.trim()}
            onPress={() => create.mutate(folderName.trim())}
          />
        </Actions>
      </Sheet>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 10 },
  line: {
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    minHeight: 52,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 14,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  opens: { flex: 1, flexDirection: "row", alignItems: "center", gap: 10 },
  path: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", rowGap: 4 },
  crumb: { flexDirection: "row", alignItems: "center", gap: 6, maxWidth: "100%", paddingEnd: 6 },
  step: { flexShrink: 1 },
  place: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
  name: { fontSize: 16, lineHeight: 22 },
  grow: { flex: 1, gap: 2 },
  marks: { flexDirection: "row", flexWrap: "wrap", gap: 6 },
  search: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    minHeight: 44,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 10,
  },
  words: { flex: 1, fontSize: 16, paddingVertical: 8 },
});
