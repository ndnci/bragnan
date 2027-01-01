import { useState, type ReactNode } from "react";
import { Linking, Pressable, StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { WebView } from "react-native-webview";
import { useTranslations } from "use-intl";
import { playerOf, type Player } from "@bragnan/client/media";
import { siteOf, type MediaView } from "@bragnan/client/views";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Text } from "@/ui/Text";
import { Picture, webPicture } from "../pictures";
import { useTheme } from "../theme";
import { useAnswer } from "./context";
import { Act, Frame, Line, Small } from "./parts";

/** The player of a link on this instance; null where it stays a link. */
export function usePlayer(url: string): Player | null {
  const api = useApi();
  const { instance, demo } = useApp();
  const me = useQuery({
    queryKey: ["me", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/me")),
    enabled: !demo,
  }).data;
  // An instance not updated yet says nothing of it.
  if (!me?.features?.includes("outside_media")) return null;
  return playerOf(url, { sites: me.video_sites ?? [], app: true });
}

/** A video or a sound of another platform (ADR-0180): nothing is asked of it before the person presses. */
export function Media(view: MediaView) {
  return <Drawn {...view} player={usePlayer(view.url)} />;
}

/** A link alone on its line: its player, or the line as it was written. */
export function MediaLink({ instead, ...view }: { url: string; title?: string; instead: ReactNode }) {
  const player = usePlayer(view.url);
  return player ? <Drawn {...view} player={player} /> : instead;
}

const opens = (url: string) => void Linking.openURL(url).catch(() => undefined);

function Drawn({ url, title, text, image, player }: MediaView & { player: Player | null }) {
  const t = useTranslations("views.media");
  const theme = useTheme();
  const { id } = useAnswer();
  const [playing, setPlaying] = useState(false);
  const name = player?.name ?? siteOf(url);
  return (
    <Frame
      title={title ?? t(player?.kind ?? "link", { name })}
      actions={playing && <Act label={t("stop")} onPress={() => setPlaying(false)} />}
    >
      {text && <Line>{text}</Line>}
      {player && playing ? (
        <PlayerPage player={player} />
      ) : (
        image && id && <Picture picture={{ path: webPicture(id, image) }} />
      )}
      <View style={styles.acts}>
        {player && !playing && (
          <Pressable
            accessibilityRole="button"
            onPress={() => setPlaying(true)}
            style={[styles.play, { backgroundColor: theme.accent }]}
          >
            <Text style={[styles.word, { color: theme.accentText }]}>{t("play")}</Text>
          </Pressable>
        )}
        <Act label={t("open", { name })} onPress={() => opens(url)} />
      </View>
      {player && !playing && <Small>{t("before", { name, play: t("play") })}</Small>}
    </Frame>
  );
}

/**
 * The player, in a page that holds nothing else: it has the address of the instance, without which YouTube does not
 * play, and nothing of its session. What the player opens goes to the person's browser.
 */
export function PlayerPage({ player }: { player: Player }) {
  const { session } = useApp();
  const base = session?.instance.url ?? player.origin;
  const page = `<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="content-security-policy" content="default-src 'none'; style-src 'unsafe-inline'; frame-src ${player.origin}">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{margin:0;height:100%;background:transparent}iframe{border:0;width:100%;height:100%}</style>
<iframe src="${player.frame.replace(/&/g, "&amp;")}" allow="autoplay; encrypted-media; fullscreen; picture-in-picture" allowfullscreen></iframe>`;
  return (
    <WebView
      source={{ html: page, baseUrl: base }}
      originWhitelist={["*"]}
      onShouldStartLoadWithRequest={(to) => {
        // The pages inside the player are its own business.
        if (
          to.isTopFrame === false ||
          to.url === "about:blank" ||
          to.url.replace(/\/$/, "") === base.replace(/\/$/, "")
        )
          return true;
        if (/^https:/.test(to.url)) opens(to.url);
        return false;
      }}
      onOpenWindow={({ nativeEvent }) =>
        /^https:/.test(nativeEvent.targetUrl) && opens(nativeEvent.targetUrl)
      }
      allowsInlineMediaPlayback
      allowsFullscreenVideo
      mediaPlaybackRequiresUserAction={false}
      allowFileAccess={false}
      sharedCookiesEnabled={false}
      incognito
      scrollEnabled={false}
      style={styles.page}
      containerStyle={[styles.frame, player.height ? { height: player.height } : { aspectRatio: 16 / 9 }]}
    />
  );
}

const styles = StyleSheet.create({
  acts: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 14, marginTop: 6 },
  play: { minHeight: 40, justifyContent: "center", paddingHorizontal: 16, borderRadius: 12 },
  word: { fontSize: 14, fontWeight: "600" },
  frame: { flex: 0, width: "100%", borderRadius: 12, overflow: "hidden" },
  page: { backgroundColor: "transparent" },
});
