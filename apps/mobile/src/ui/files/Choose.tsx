/**
 * Choosing in the files of Bragnan, the same wherever something is chosen (ADR-0300): one goes through the folders as in Files, and
 * what is on the phone is sent there first.
 */
import { useDeferredValue, useRef, useState, type ReactNode } from "react";
import { Pressable, ScrollView, StyleSheet, useWindowDimensions, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { forget, fromFiles, pickFiles, pickPhotos, uploadFile, type PhoneFile } from "@/attach";
import { useApi, useApp } from "@/state";
import { Tile } from "../composer/More";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { Pick as PickOne } from "../Pick";
import { Segments } from "../Segments";
import { Sheet } from "../Sheet";
import { SkeletonRows } from "../Skeleton";
import { Text } from "../Text";
import { useTheme } from "../theme";
import { FileRow, FolderPath, FolderRow, SearchFiles } from "./Rows";

type Entry = Schemas["FileEntry"];
const VIEWS = ["all", "recent", "favorites"] as const;

interface Choosing {
  what: "file" | "files" | "folder";
  /** By its kind and its name; everything otherwise. */
  fits?: (mime: string, name: string) => boolean;
  /** Where the phone's own are looked for; none can be sent without it. */
  bring?: "photos" | "files";
  /** The only space it may come from; any of the person's otherwise. */
  space?: string;
  /** Where it opens. */
  from?: string;
  /** All of the files is an answer too, where a folder is chosen. */
  root?: boolean;
  /** A folder that is moved: it is not a place for itself. */
  not?: string;
  /** What the button does, when it is more than to choose. */
  confirm?: string;
  /** Of several, no more than these. */
  most?: number;
  onFiles?: (files: Entry[]) => void;
  onFolder?: (folder: string | null, space: string | undefined) => void;
}

export function ChooseSheet({
  open,
  title,
  onClose,
  onGone,
  ...choosing
}: Choosing & { open: boolean; title?: string; onClose: () => void; onGone?: () => void }) {
  const t = useTranslations("shared.files.choose");
  const tc = useTranslations("common");
  const failure = useFailure();
  const { session } = useApp();
  const qc = useQueryClient();
  const { bring, fits, onFiles } = choosing;
  const send = useMutation({
    mutationFn: async (to: { folder: string | null; space?: string }) => {
      const picked = await (bring === "photos" ? pickPhotos() : pickFiles(choosing.what === "files"));
      try {
        const sent: Entry[] = [];
        const good = picked.filter((f) => !fits || fits(f.type, f.name));
        for (const file of choosing.what === "files" ? good : good.slice(0, 1))
          sent.push(await uploadFile(session!, file, to));
        return sent;
      } finally {
        forget(picked);
      }
    },
    onSuccess: (sent) => {
      if (sent.length === 0) return;
      void qc.invalidateQueries({ queryKey: ["files"] });
      onFiles?.(sent);
    },
  });
  /** The phone's own pickers open once the sheet is gone. */
  const after = useRef<(() => void) | null>(null);
  return (
    <>
      <Sheet
        open={open}
        title={title ?? t(`title.${choosing.what}`)}
        close={tc("cancel")}
        onClose={onClose}
        onGone={() => {
          after.current?.();
          after.current = null;
          onGone?.();
        }}
      >
        <Browse
          {...choosing}
          onBring={(to) => {
            after.current = () => send.mutate(to);
            onClose();
          }}
        />
      </Sheet>
      {send.isPending && <SkeletonRows />}
      {send.isError && <Notice tone="danger">{failure(send.error)}</Notice>}
    </>
  );
}

function Browse({
  what,
  fits,
  bring,
  space: only,
  from,
  root,
  not,
  confirm,
  most,
  onFiles,
  onFolder,
  onBring,
}: Choosing & { onBring: (to: { folder: string | null; space?: string }) => void }) {
  const t = useTranslations("files");
  const ts = useTranslations("shared.files");
  const te = useTranslations("shared.files.explorer");
  const tc = useTranslations("shared.files.choose");
  const failure = useFailure();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const [view, setView] = useState<(typeof VIEWS)[number]>("all");
  const [moved, setMoved] = useState<{ folder: string | null; space?: string }>();
  const here = moved?.folder ?? (moved ? null : (from ?? null));
  const [words, setWords] = useState("");
  const q = useDeferredValue(words.trim());
  const [chosen, setChosen] = useState<Entry[]>([]);
  /** The name of a new folder, while it is written. */
  const [name, setName] = useState<string>();
  const space = moved?.space ?? only;
  const query = {
    ...(view === "favorites"
      ? { favorites: true }
      : view === "recent"
        ? { recent: true }
        : q
          ? { q }
          : { folder_id: here }),
    ...(space && { workspace_id: space }),
  };
  const listing = useQuery({
    queryKey: ["files", instance?.id, query],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query } })),
    placeholderData: (before) => before,
    refetchInterval: LIVE_REREAD_MS,
  });
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const spaces = only ? [] : (me.data?.workspaces ?? []);
  const create = useMutation({
    mutationFn: (called: string) =>
      unwrap(
        api.POST("/api/v1/folders", {
          body: { name: called, parent_id: here, workspace_id: listing.data?.workspace_id },
        }),
      ),
    onSuccess: (folder) => {
      setName(undefined);
      setMoved({ folder: folder.id, space });
      void qc.invalidateQueries({ queryKey: ["files"] });
    },
  });
  const inFolder = view === "all" && !q;
  const data = listing.data;
  const path = [...(data?.path ?? []), ...(data?.folder ? [data.folder] : [])];
  const open = (folder: string | null) => {
    setWords("");
    setView("all");
    setMoved({ folder, space });
  };
  const into = path.at(-1)?.name ?? (root ? t("root") : undefined);
  const full = most !== undefined && chosen.length >= most;
  const press = (file: Entry) => {
    if (what === "file") return onFiles?.([file]);
    setChosen(
      chosen.some((c) => c.id === file.id) ? chosen.filter((c) => c.id !== file.id) : [...chosen, file],
    );
  };
  const { height } = useWindowDimensions();
  const nothing = data && !listing.isPlaceholderData && data.folders.length + data.files.length === 0;
  return (
    <>
      <ScrollView
        keyboardShouldPersistTaps="handled"
        style={[styles.list, { height: height * 0.68 }]}
        contentContainerStyle={styles.lines}
        testID="choose-file"
      >
        {spaces.length > 1 && (
          <PickOne
            titled
            label={te("space")}
            options={spaces.map((w) => ({
              value: w.id,
              label: w.kind === "personal" && w.default_name ? tc("personal") : w.name,
            }))}
            chosen={[space ?? data?.workspace_id ?? ""]}
            onChange={([id]) => {
              setChosen([]);
              setMoved({ folder: null, space: id });
            }}
          />
        )}
        {what !== "folder" && (
          <Segments
            label={ts("views.label")}
            value={view}
            onChange={setView}
            options={VIEWS.map((v) => ({ value: v, label: ts(`views.${v}`) }))}
          />
        )}
        {view === "all" && <SearchFiles value={words} onChange={setWords} />}
        {inFolder && (
          <Actions end>
            {name === undefined && (bring || what === "folder") && (
              <Button
                small
                kind="neutral"
                icon="folderPlus"
                label={ts("newFolder")}
                onPress={() => setName("")}
              />
            )}
            {bring && (
              <Button
                small
                icon={bring === "photos" ? "photo" : "attach"}
                label={t("upload")}
                onPress={() => onBring({ folder: here, space: data?.workspace_id })}
              />
            )}
          </Actions>
        )}
        {inFolder && name !== undefined && (
          <>
            <Field
              label={ts("folderName")}
              value={name}
              onChangeText={setName}
              maxLength={200}
              autoFocus
              returnKeyType="done"
              onSubmitEditing={() => name.trim() && create.mutate(name.trim())}
            />
            {create.error && <Notice tone="danger">{failure(create.error)}</Notice>}
            <Actions end>
              <Button
                small
                label={ts("create")}
                busy={create.isPending}
                disabled={!name.trim()}
                onPress={() => create.mutate(name.trim())}
              />
            </Actions>
          </>
        )}
        {inFolder && path.length > 0 && <FolderPath path={path} onOpen={open} />}
        {listing.isError && <Notice tone="danger">{failure(listing.error)}</Notice>}
        {data?.folders
          .filter((f) => f.id !== not)
          .map((f) => (
            <FolderRow key={f.id} folder={f} onPress={() => open(f.id)} />
          ))}
        {data?.files.map((f) => {
          const on = chosen.some((c) => c.id === f.id);
          const suits = what !== "folder" && f.scan_status !== "infected" && (!fits || fits(f.mime, f.name));
          return (
            <FileRow
              key={f.id}
              file={f}
              chosen={what === "files" ? on : undefined}
              off={suits ? what === "files" && full && !on : te("unfit")}
              onPress={() => press(f)}
            />
          );
        })}
        {nothing && (
          <Note>
            {view === "favorites"
              ? ts("emptyFavorites")
              : view === "recent"
                ? te("noRecent")
                : q
                  ? ts("noMatch")
                  : t("empty")}
          </Note>
        )}
        {listing.isLoading && <SkeletonRows />}
      </ScrollView>
      {what === "folder" && (
        <View style={styles.foot}>
          <Icon name="files" color={theme.accent} size={18} />
          <Text numberOfLines={2} style={[styles.into, { color: theme.text }]}>
            {(inFolder && into) || tc("first.folder")}
          </Text>
          <Button
            label={confirm ?? tc("do")}
            disabled={!inFolder || !into || !data || listing.isPlaceholderData}
            onPress={() => onFolder?.(here, data?.workspace_id)}
          />
        </View>
      )}
      {what === "files" && (
        <View style={styles.foot}>
          <Text numberOfLines={2} style={[styles.into, { color: theme.text }]}>
            {full ? tc("full", { count: most }) : chosen.map((f) => f.name).join(", ") || tc("first.files")}
          </Text>
          <Button
            label={confirm ?? tc("do")}
            disabled={chosen.length === 0}
            onPress={() => onFiles?.(chosen)}
          />
        </View>
      )}
    </>
  );
}

/** The field: what is chosen, and a press opens the files. */
function Opener({
  label,
  said,
  icon,
  value,
  nothing,
  onPress,
}: {
  label: string;
  said: boolean;
  icon: IconName;
  value?: string;
  nothing: string;
  onPress: () => void;
}) {
  const theme = useTheme();
  return (
    <>
      {said && <Label>{label}</Label>}
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityValue={{ text: value ?? nothing }}
        onPress={onPress}
        style={[styles.field, { borderColor: theme.line, backgroundColor: theme.surface }]}
      >
        <Icon name={icon} size={18} color={value ? theme.accent : theme.muted} />
        <Text numberOfLines={1} style={[styles.value, { color: value ? theme.text : theme.muted }]}>
          {value ?? nothing}
        </Text>
      </Pressable>
    </>
  );
}

interface FieldProps {
  label: string;
  /** The label is written over the field too. */
  said?: boolean;
  about?: string;
}

/** One of the files, or one of this phone, which goes there first. */
export function ChooseFile({
  value,
  label,
  said = true,
  about,
  nothing,
  bring = "files",
  fits,
  onChange,
}: FieldProps &
  Pick<Choosing, "fits" | "bring"> & {
    value?: string;
    /** Said in the field while none is chosen. */
    nothing?: string;
    onChange: (file: string, name: string) => void;
  }) {
  const t = useTranslations("shared.files.choose");
  const api = useApi();
  const { instance } = useApp();
  const [open, setOpen] = useState(false);
  const chosen = useQuery({
    queryKey: ["files", instance?.id, "one", value],
    enabled: !!value,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id: value! } } })),
  });
  return (
    <View style={styles.whole}>
      <Opener
        label={label}
        said={said}
        icon={bring === "photos" ? "photo" : "file"}
        value={value ? (chosen.isError ? t("gone") : (chosen.data?.name ?? "…")) : undefined}
        nothing={nothing ?? t("title.file")}
        onPress={() => setOpen(true)}
      />
      {about && <Note>{about}</Note>}
      <ChooseSheet
        what="file"
        open={open}
        bring={bring}
        fits={fits}
        from={chosen.data?.folder_id ?? undefined}
        onClose={() => setOpen(false)}
        onFiles={([file]) => {
          setOpen(false);
          if (file) onChange(file.id, file.name);
        }}
      />
    </View>
  );
}

/** Several of the files: those chosen, each with what takes it away, and a button for more. */
export function ChooseFiles({
  value,
  label,
  said = true,
  about,
  most,
  space,
  onChange,
}: FieldProps &
  Pick<Choosing, "most" | "space"> & {
    value: { id: string; name: string }[];
    onChange: (files: { id: string; name: string }[]) => void;
  }) {
  const t = useTranslations("shared.files.choose");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const full = most !== undefined && value.length >= most;
  return (
    <View style={styles.whole}>
      {said && <Label>{label}</Label>}
      {value.map((f) => (
        <View key={f.id} style={[styles.field, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <Icon name="file" size={18} color={theme.accent} />
          <Text numberOfLines={1} style={[styles.value, { color: theme.text }]}>
            {f.name}
          </Text>
          <IconButton
            icon="trash"
            label={t("remove", { name: f.name })}
            onPress={() => onChange(value.filter((v) => v.id !== f.id))}
          />
        </View>
      ))}
      {about && <Note>{about}</Note>}
      {full ? (
        <Note>{t("full", { count: most })}</Note>
      ) : (
        <Actions>
          <Button small kind="light" icon="plus" label={t("title.files")} onPress={() => setOpen(true)} />
        </Actions>
      )}
      <ChooseSheet
        what="files"
        open={open}
        bring="files"
        space={space}
        most={most === undefined ? undefined : most - value.length}
        onClose={() => setOpen(false)}
        onFiles={(files) => {
          setOpen(false);
          const more = files.filter((f) => !value.some((v) => v.id === f.id));
          onChange([...value, ...more.map(({ id, name }) => ({ id, name }))].slice(0, most));
        }}
      />
    </View>
  );
}

/** A folder of the files. `root`: all of them is an answer too. `usual`: the one it is when none is chosen. */
export function ChooseFolder({
  value,
  label,
  said = true,
  about,
  root,
  usual,
  space,
  onChange,
}: FieldProps &
  Pick<Choosing, "root" | "space"> & {
    value?: string | null;
    usual?: string;
    onChange: (folder: string | null) => void;
  }) {
  const t = useTranslations("shared.files.choose");
  const all = useTranslations("files")("root");
  const api = useApi();
  const { instance } = useApp();
  const [open, setOpen] = useState(false);
  const there = useQuery({
    queryKey: ["files", instance?.id, { folder_id: value ?? null }],
    enabled: !!value,
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { folder_id: value } } })),
  });
  const folder = there.data?.folder;
  const gone = there.isError || !!folder?.deleted_at;
  const way = folder && [...(there.data?.path ?? []), folder].map((f) => f.name).join(" / ");
  return (
    <View style={styles.whole}>
      <Opener
        label={label}
        said={said}
        icon="files"
        value={value ? (gone ? t("gone") : (way ?? "…")) : root ? all : usual}
        nothing={t("title.folder")}
        onPress={() => setOpen(true)}
      />
      {about && <Note>{about}</Note>}
      {usual && value && (
        <Actions>
          <Button small kind="quiet" label={t("clear")} onPress={() => onChange(null)} />
        </Actions>
      )}
      <ChooseSheet
        what="folder"
        open={open}
        root={root}
        space={space}
        from={value && !gone ? value : undefined}
        onClose={() => setOpen(false)}
        onFolder={(id) => {
          setOpen(false);
          onChange(id);
        }}
      />
    </View>
  );
}

/**
 * Files to read, which need not be kept: those of this phone, or some that are in Files already. `onGive` gets what brings them, asked
 * once the sheet is gone. `tiles`: other ways, such as the camera.
 */
export function GiveSheet({
  open,
  title,
  many = false,
  fits,
  tiles = [],
  onClose,
  onGive,
  children,
}: {
  open: boolean;
  title: string;
  many?: boolean;
  fits?: Choosing["fits"];
  tiles?: { icon: IconName; label: string; run: () => void }[];
  onClose: () => void;
  onGive: (bring: () => Promise<PhoneFile[]>) => void;
  children?: ReactNode;
}) {
  const t = useTranslations("files");
  const ty = useTranslations("shared.files.choose");
  const tp = useTranslations("pick");
  const { session } = useApp();
  const [choosing, setChoosing] = useState(false);
  const after = useRef<(() => void) | null>(null);
  const choose = (then: () => void) => () => {
    after.current = then;
    onClose();
  };
  return (
    <>
      <Sheet
        scrolls
        open={open}
        title={title}
        close={tp("close")}
        onClose={onClose}
        onGone={() => {
          after.current?.();
          after.current = null;
        }}
      >
        <View style={styles.tiles}>
          {tiles.map((x) => (
            <Tile key={x.label} icon={x.icon} label={x.label} onPress={choose(x.run)} />
          ))}
          <Tile icon="attach" label={t("phone")} onPress={choose(() => onGive(() => pickFiles(many)))} />
          <Tile icon="files" label={ty("yours")} onPress={choose(() => setChoosing(true))} />
        </View>
        {children}
      </Sheet>
      <ChooseSheet
        what={many ? "files" : "file"}
        open={choosing}
        fits={fits}
        onClose={() => setChoosing(false)}
        onFiles={(files) => {
          setChoosing(false);
          if (session) onGive(() => fromFiles(session, files));
        }}
      />
    </>
  );
}

const styles = StyleSheet.create({
  whole: { gap: 6 },
  // As tall whatever the folder holds: the button stays under the finger.
  list: { flexShrink: 1, flexGrow: 0 },
  lines: { gap: 8, paddingBottom: 4 },
  foot: { flexDirection: "row", alignItems: "center", gap: 8 },
  into: { flex: 1, fontSize: 15, lineHeight: 21, fontWeight: "600" },
  field: {
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 12,
  },
  value: { flex: 1, fontSize: 16, lineHeight: 22 },
  tiles: { flexDirection: "row", gap: 10 },
});
