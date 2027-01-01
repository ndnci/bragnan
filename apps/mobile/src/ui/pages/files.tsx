/** The files on a page (ADR-0276): a folder one goes through, and a file or a folder within reach, as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { isAsking } from "@bragnan/client/asking";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { folderPaths } from "@bragnan/client/folders";
import { inUnit } from "@bragnan/client/measure";
import type { TileConfig } from "@bragnan/client/pages";
import { unwrap } from "@bragnan/sdk";
import { keepFolder, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { FileMark } from "../FileMark";
import { Icon } from "../icons";
import { Label, Note, Notice, Row, Toggle } from "../kit";
import { Pick, PickFound } from "../Pick";
import { Picture } from "../pictures";
import { Segments } from "../Segments";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Failed, Line, LINES, styles } from "./parts";

const ROOT = "";

/** What a folder holds; without one, what is in none. */
function useListing(folder: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["files", instance?.id, { folder_id: folder || null }],
    queryFn: () =>
      unwrap(api.GET("/api/v1/files", { params: { query: folder ? { folder_id: folder } : {} } })),
    placeholderData: keepPreviousData,
    refetchInterval: LIVE_REREAD_MS,
  });
}

/** Opens Files on a folder: a second press on the same one goes there again. */
export function useOpenFolder() {
  const router = useRouter();
  return (folder: string) =>
    router.navigate({ pathname: "/files", params: { folder, asked: String(Date.now()) } });
}

/** The first things of a folder, and the way into those it holds. */
export function FolderTile({ id, config, tone }: { id: string; config: TileConfig; tone: string }) {
  const kept = useChoices();
  // What the phone keeps is there an instant after the app opens: the folder is not shown twice.
  return config.last && !kept ? (
    <SkeletonRows />
  ) : (
    <Folder
      key={`${config.folder_id}${config.last}`}
      id={id}
      config={config}
      tone={tone}
      last={config.last ? kept?.folders[id] : undefined}
    />
  );
}

function Folder({ id, config, tone, last }: { id: string; config: TileConfig; tone: string; last?: string }) {
  const t = useTranslations("shared.pages.tile");
  const te = useTranslations("shared.files.explorer");
  const gone = useTranslations("shared.pages.file")("gone");
  const format = useFormatter();
  const router = useRouter();
  const openFolder = useOpenFolder();
  const start = config.folder_id ?? ROOT;
  const [here, setHere] = useState(last ?? start);
  const listing = useListing(here);
  // The one that was left last is gone, or in the trash: back to the one that was chosen.
  const trashed = !listing.isPlaceholderData && !!listing.data?.folder?.deleted_at;
  if ((listing.isError || trashed) && here !== start) setHere(start);
  if (listing.isError) return <Failed error={listing.error} />;
  if (trashed) return <Note>{gone}</Note>;
  if (!listing.data) return <SkeletonRows />;
  const goTo = (folder: string) => {
    setHere(folder);
    if (config.last) void keepFolder(id, folder);
  };
  const { folder, folders, files } = listing.data;
  const above = listing.data.path.at(-1);
  const all = folders.length + files.length;
  const shownFolders = folders.slice(0, LINES);
  return (
    <View>
      {folder && here !== ROOT && (
        <Line
          icon="up"
          tone={tone}
          name={folder.name}
          about={te("up")}
          onPress={() => goTo(above?.id ?? ROOT)}
        />
      )}
      {all === 0 && <Note>{te("holds", { count: 0 })}</Note>}
      {shownFolders.map((f) => (
        <Line
          key={f.id}
          icon="files"
          tone={tone}
          name={f.name}
          about={te("holds", { count: f.items })}
          onPress={() => goTo(f.id)}
        />
      ))}
      {files.slice(0, LINES - shownFolders.length).map((f) => (
        <Line
          key={f.id}
          mark={<FileMark mime={f.mime} />}
          name={f.name}
          onPress={() => router.push({ pathname: "/file/[id]", params: { id: f.id } })}
        />
      ))}
      {all > LINES && (
        <Line
          name={t("firstRows", { shown: format.number(LINES), total: format.number(all) })}
          end={<Icon name="next" color={tone} size={18} />}
          onPress={() => openFolder(here)}
        />
      )}
    </View>
  );
}

/** One file or one folder: a press opens it. */
export function FileTile({ config, tone }: { config: TileConfig; tone: string }) {
  return config.file_id ? (
    <OneFile id={config.file_id} />
  ) : config.folder_id ? (
    <OneFolder id={config.folder_id} tone={tone} />
  ) : null;
}

function OneFile({ id }: { id: string }) {
  const gone = useTranslations("shared.pages.file")("gone");
  const t = useTranslations("files");
  const theme = useTheme();
  const format = useFormatter();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const file = useQuery({
    queryKey: ["files", instance?.id, "one", id],
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id } } })),
  });
  if (file.isError || file.data?.deleted_at) return <Note>{gone}</Note>;
  if (!file.data) return <SkeletonRows />;
  const { name, mime, size, updated_at, scan_status } = file.data;
  const amount = inUnit(size);
  const about = t("size", {
    size: format.number(amount.value, { style: "unit", unit: amount.unit, maximumFractionDigits: 1 }),
    date: format.dateTime(new Date(updated_at), { dateStyle: "medium" }),
  });
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${name}, ${about}`}
      onPress={() => router.push({ pathname: "/file/[id]", params: { id } })}
      style={({ pressed }) => [styles.rows, pressed && { opacity: 0.6 }]}
    >
      {mime.startsWith("image/") && scan_status !== "infected" && (
        // The press is that of the whole widget: it opens the file, where the picture is large.
        <View pointerEvents="none" style={own.picture}>
          <Picture picture={{ file: id }} small fit="whole" />
        </View>
      )}
      <View style={styles.line}>
        <FileMark mime={mime} />
        <View style={styles.said}>
          <Text numberOfLines={2} style={[styles.name, styles.strong, { color: theme.text }]}>
            {name}
          </Text>
          <Text style={[styles.about, { color: theme.muted }]}>{about}</Text>
        </View>
      </View>
    </Pressable>
  );
}

function OneFolder({ id, tone }: { id: string; tone: string }) {
  const gone = useTranslations("shared.pages.file")("gone");
  const te = useTranslations("shared.files.explorer");
  const openFolder = useOpenFolder();
  const listing = useListing(id);
  const folder = listing.data?.folder;
  if (listing.isError || folder?.deleted_at) return <Note>{gone}</Note>;
  if (!folder) return <SkeletonRows />;
  return (
    <Line
      icon="files"
      tone={tone}
      name={folder.name}
      about={te("holds", { count: folder.items })}
      onPress={() => openFolder(id)}
    />
  );
}

/** The folders of the person, each with its way; `root` adds all of the files. */
function FolderPick({
  root,
  value,
  onChange,
}: {
  root?: boolean;
  value?: string;
  onChange: (folder: string | undefined) => void;
}) {
  const t = useTranslations("shared.pages.tile");
  const all = useTranslations("files")("root");
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const folders = useQuery({
    queryKey: ["files", instance?.id, "folders"],
    queryFn: () => unwrap(api.GET("/api/v1/folders", { params: { query: {} } })),
  });
  return (
    <>
      <Label>{t("folder")}</Label>
      <Pick
        label={t("folder")}
        options={[...(root ? [{ value: ROOT, label: all }] : []), ...folderPaths(folders.data ?? [])]}
        chosen={value ? [value] : root ? [ROOT] : []}
        onChange={([one]) => onChange(one || undefined)}
      />
      {folders.isError && <Notice tone="danger">{failure(folders.error)}</Notice>}
    </>
  );
}

export function FolderFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <View style={own.field}>
      <FolderPick
        root
        value={config.folder_id}
        onChange={(folder_id) =>
          onChange({ ...(folder_id && { folder_id }), ...(config.last && { last: true }) })
        }
      />
      <Note>{t("folderAbout")}</Note>
      <Row>
        <View style={own.said}>
          <Label>{t("last")}</Label>
          <Note>{t("lastAbout")}</Note>
        </View>
        <Toggle
          label={t("last")}
          value={!!config.last}
          onChange={(last) =>
            onChange({ ...(config.folder_id && { folder_id: config.folder_id }), ...(last && { last }) })
          }
        />
      </Row>
    </View>
  );
}

export function FileFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const [what, setWhat] = useState<"file" | "folder">(config.folder_id ? "folder" : "file");
  const [q, setQ] = useState("");
  const [name, setName] = useState("");
  const id = config.file_id;
  const found = useQuery({
    queryKey: ["files", instance?.id, "choice", q],
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: q ? { q } : { recent: true } } })),
  });
  const chosen = useQuery({
    queryKey: ["files", instance?.id, "one", id],
    enabled: !!id && !name,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id: id! } } })),
  });
  const files = found.data?.files ?? [];
  return (
    <View style={own.field}>
      <Segments
        label={t("what")}
        value={what}
        options={[
          { value: "file", label: t("file") },
          { value: "folder", label: t("folder") },
        ]}
        onChange={(now) => {
          setWhat(now);
          setName("");
          onChange({});
        }}
      />
      {what === "folder" ? (
        <FolderPick
          value={config.folder_id}
          onChange={(folder_id) => onChange(folder_id ? { folder_id } : {})}
        />
      ) : (
        <>
          <Label>{t("file")}</Label>
          <PickFound
            label={t("file")}
            value={id ? name || chosen.data?.name || "" : ""}
            nothing={found.isError ? failure(found.error) : t("fileNone")}
            searching={isAsking(found)}
            options={files.map((f) => ({ value: f.id, label: f.name }))}
            onSearch={setQ}
            onPick={(file_id) => {
              setName(files.find((f) => f.id === file_id)?.name ?? "");
              onChange({ file_id });
            }}
          />
          <Note>{t("fileAbout")}</Note>
        </>
      )}
    </View>
  );
}

const own = StyleSheet.create({
  field: { gap: 6 },
  said: { flex: 1, gap: 2 },
  // As on the web, whatever its shape: one in height would hide the rest of the page.
  picture: { height: 180 },
});
