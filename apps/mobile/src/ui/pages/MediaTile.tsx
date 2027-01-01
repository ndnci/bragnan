/** A video or a sound on a page (ADR-0288): one of the files, or its page on another site, as on the web. */
import { useEffect, useEffectEvent, useState } from "react";
import { Linking, Pressable, StyleSheet, View } from "react-native";
import { useEvent } from "expo";
import { useVideoPlayer, VideoView, type VideoSource } from "expo-video";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { PLAYERS, waiting } from "@bragnan/client/media";
import { siteAddress, type TileConfig } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { PlayerPage, usePlayer } from "../answer/Media";
import { Icon } from "../icons";
import { Button, Field, Note, Notice } from "../kit";
import { Segments } from "../Segments";
import { TileSkeleton } from "./Waiting";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { FileField, type Part } from "./fields";

export function MediaTile({
  config,
  title,
  tone,
}: {
  config: TileConfig;
  title: string | null;
  tone: string;
}) {
  if (config.file_id) return <Own key={config.file_id} id={config.file_id} tone={tone} />;
  return config.url ? <Elsewhere key={config.url} url={config.url} title={title} /> : null;
}

/** The player of the other site, there at once: whoever put it on the page chose it (ADR-0295). It waits to be pressed. */
function Elsewhere({ url, title }: { url: string; title: string | null }) {
  const t = useTranslations("views.media");
  const theme = useTheme();
  const player = usePlayer(url);
  const name = player?.name ?? siteOf(url);
  return (
    <View style={styles.field}>
      {player ? (
        <PlayerPage player={waiting(player)} />
      ) : (
        // The widget says its title already.
        !title && <Text style={[styles.name, { color: theme.text }]}>{t("link", { name })}</Text>
      )}
      <Button
        small
        kind="neutral"
        label={t("open", { name })}
        onPress={() => void Linking.openURL(url).catch(() => undefined)}
      />
    </View>
  );
}

/** One of the files, ready to play. */
function Own({ id, tone }: { id: string; tone: string }) {
  const t = useTranslations("shared.pages.media");
  const api = useApi();
  const { instance, session } = useApp();
  const file = useQuery({
    queryKey: ["file", instance?.id, id, "name"],
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id } } })),
  });
  // The access of this phone is in what is asked, never in the address, and never kept.
  const open = useQuery({
    queryKey: ["file", instance?.id, id, "played"],
    enabled: !!session,
    staleTime: Infinity,
    gcTime: 0,
    queryFn: async () => ({
      uri: `${session!.instance.url}/api/v1/files/${encodeURIComponent(id)}/content`,
      headers: { authorization: `Bearer ${await session!.accessToken()}` },
    }),
  });
  // The access lasts a few minutes: what is played later asks for another one, once.
  const [again, setAgain] = useState(false);
  const lost = () => {
    if (again) return;
    setAgain(true);
    void open.refetch();
  };
  if (file.isError || open.isError) return <Note>{t("gone")}</Note>;
  if (!file.data || (session && !open.data)) return <TileSkeleton kind="media" />;
  const { name, mime } = file.data;
  return (
    <Playing
      key={open.dataUpdatedAt}
      source={open.data ?? null}
      name={name}
      video={mime.startsWith("video/")}
      tone={tone}
      onLost={lost}
    />
  );
}

function Playing({
  source,
  name,
  video,
  tone,
  onLost,
}: {
  source: VideoSource;
  name: string;
  video: boolean;
  tone: string;
  onLost: () => void;
}) {
  const t = useTranslations("shared.pages.media");
  const player = useVideoPlayer(source, (p) => {
    p.timeUpdateEventInterval = 1;
    // Only its beginning is read before somebody presses: a video is large.
    p.bufferOptions = { preferredForwardBufferDuration: 2 };
  });
  const { status } = useEvent(player, "statusChange", { status: player.status });
  const failed = useEffectEvent(onLost);
  useEffect(() => {
    if (status === "error") failed();
  }, [status]);
  if (status === "error") return <Note>{t("gone")}</Note>;
  return video ? (
    <VideoView
      player={player}
      nativeControls
      contentFit="contain"
      accessibilityLabel={name}
      style={styles.video}
    />
  ) : (
    <Sound player={player} name={name} tone={tone} />
  );
}

const clock = (seconds: number) => {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

function Sound({
  player,
  name,
  tone,
}: {
  player: ReturnType<typeof useVideoPlayer>;
  name: string;
  tone: string;
}) {
  const t = useTranslations("shared.pages.phone");
  const theme = useTheme();
  const { isPlaying } = useEvent(player, "playingChange", { isPlaying: player.playing });
  const { currentTime } = useEvent(player, "timeUpdate", {
    currentTime: player.currentTime,
    currentLiveTimestamp: null,
    currentOffsetFromLive: null,
    bufferedPosition: 0,
  });
  const length = player.duration;
  const press = () => {
    if (isPlaying) return player.pause();
    // At its end, it starts again.
    if (length > 0 && currentTime >= length - 0.5) player.replay();
    player.play();
  };
  return (
    <View style={styles.sound}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t(isPlaying ? "pause" : "play", { name })}
        onPress={press}
        style={({ pressed }) => [styles.mark, { backgroundColor: tone }, pressed && { opacity: 0.7 }]}
      >
        <Icon name={isPlaying ? "pause" : "resume"} color={theme.surface} size={26} />
      </Pressable>
      <View style={styles.grow}>
        <Text numberOfLines={2} style={[styles.name, { color: theme.text }]}>
          {name}
        </Text>
        <View style={[styles.way, { backgroundColor: theme.line }]}>
          <View
            style={[
              styles.done,
              {
                backgroundColor: tone,
                width: `${length > 0 ? Math.min(100, (currentTime / length) * 100) : 0}%`,
              },
            ]}
          />
        </View>
        <Text style={[styles.time, { color: theme.muted }]}>
          {length > 0 ? `${clock(currentTime)} / ${clock(length)}` : clock(currentTime)}
        </Text>
      </View>
    </View>
  );
}

/** What plays: the page of a video or a sound, or one of the files. */
export function MediaFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.media");
  const tt = useTranslations("shared.pages.tile");
  const format = useFormatter();
  const [from, setFrom] = useState<"link" | "file">(config.file_id ? "file" : "link");
  const url = config.url ?? "";
  const address = siteAddress(url);
  const plays = usePlayer(address ?? "");
  return (
    <>
      <Segments
        label={t("from")}
        value={from}
        options={[
          { value: "link", label: t("link") },
          { value: "file", label: t("file") },
        ]}
        onChange={(now) => {
          setFrom(now);
          onChange({});
        }}
      />
      {from === "link" ? (
        <View style={styles.field}>
          <Field
            label={t("url")}
            placeholder="https://"
            maxLength={2000}
            autoCapitalize="none"
            autoCorrect={false}
            keyboardType="url"
            value={url}
            onChangeText={(typed) => onChange({ url: typed })}
          />
          <Note>{t("urlAbout", { sites: format.list(PLAYERS) })}</Note>
          {/* While it is typed, only what can no longer become an address is said to be wrong. */}
          {/\s/.test(url.trim()) && !address && <Notice>{tt("linkWrong")}</Notice>}
          {address && <Note>{plays ? t("seen", { name: plays.name }) : t("noPlayer")}</Note>}
        </View>
      ) : (
        <FileField
          id={config.file_id}
          label={t("own")}
          about={tt("imageAbout")}
          nothing={t("none")}
          upload={t("upload")}
          icon="movie"
          fits={(mime) => mime.startsWith("video/") || mime.startsWith("audio/")}
          bring="files"
          onChange={(file_id) => onChange({ file_id })}
        />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  grow: { flex: 1, gap: 6 },
  mark: { width: 56, height: 56, borderRadius: 18, alignItems: "center", justifyContent: "center" },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  video: { width: "100%", aspectRatio: 16 / 9, borderRadius: 12, backgroundColor: "#000" },
  sound: { flexDirection: "row", alignItems: "center", gap: 14, paddingVertical: 6 },
  way: { height: 4, borderRadius: 2, overflow: "hidden" },
  done: { height: 4 },
  time: { fontSize: 13, lineHeight: 18, fontVariant: ["tabular-nums"] },
});
