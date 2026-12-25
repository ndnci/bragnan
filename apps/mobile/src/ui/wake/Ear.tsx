/**
 * The microphone kept open for the phrase (ADR-0146). The sound goes to a page of the instance that nobody sees,
 * with the engine of the web app in it, and never further: it says when it heard the phrase. The app opens the
 * microphone itself: that page could not on an instance without HTTPS, and it closes as soon as it is not needed.
 */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { StyleSheet } from "react-native";
import { getRecordingPermissionsAsync, setAudioModeAsync, useAudioStream } from "expo-audio";
import { WebView } from "react-native-webview";
import { toText, type News, type Order } from "@bragnan/wake";
import { holdMicrophone, type WakeTrouble } from "@/wake";

const RATE = 16_000;
const KINDS: readonly string[] = ["page", "ready", "failed", "talking", "said", "spotted"];

/** What the page says, or `null` when it is something else. */
function read(text: string): News | { kind: "page" } | null {
  try {
    const said = JSON.parse(text) as News | null;
    return said && KINDS.includes(said.kind) ? said : null;
  } catch {
    return null;
  }
}

export function Ear({
  url,
  hearing,
  order,
  onNews,
  onLost,
}: {
  /** The address of the instance. */
  url: string;
  /** Whether the microphone is open; without it, the engine stays ready. */
  hearing: boolean;
  order: Exclude<Order, { kind: "open" }>;
  onNews: (news: News) => void;
  onLost: (why: WakeTrouble) => void;
}) {
  const web = useRef<ComponentRef<typeof WebView>>(null);
  const [page, setPage] = useState(false);
  const [ready, setReady] = useState(false);
  /** The rate the engine was opened with: 0 before. */
  const rate = useRef(0);
  const latest = useRef({ onNews, onLost });
  useEffect(() => {
    latest.current = { onNews, onLost };
  });
  const run = (code: string) => web.current?.injectJavaScript(`${code};true;`);

  const { stream } = useAudioStream({
    sampleRate: RATE,
    channels: 1,
    encoding: "int16",
    onBuffer: ({ data, sampleRate }) => {
      if (!page) return;
      if (rate.current === 0) {
        rate.current = sampleRate;
        run(`bragnan.open(${sampleRate})`);
      }
      // Another microphone took over, at another rate: the engine starts again with it.
      else if (rate.current !== sampleRate) return latest.current.onLost("failed");
      run(`bragnan.hear("${toText(data)}")`);
    },
  });

  useEffect(() => {
    if (!hearing) return;
    let left = false;
    const open = async () => {
      if (!(await getRecordingPermissionsAsync()).granted) {
        if (!left) latest.current.onLost("denied");
        return;
      }
      if (!left) await setAudioModeAsync({ allowsRecording: true, playsInSilentMode: true });
      if (!left) await stream.start();
    };
    const opened = open().catch(() => {
      if (!left) latest.current.onLost("failed");
    });
    const close = holdMicrophone(async () => {
      left = true;
      await opened;
      try {
        stream.stop();
      } catch {
        // Gone with the screen, and its microphone with it.
      }
      await setAudioModeAsync({ allowsRecording: false, playsInSilentMode: true }).catch(() => undefined);
    });
    return () => void close();
  }, [hearing, stream]);

  const said = JSON.stringify(order);
  useEffect(() => {
    if (ready) run(`bragnan.order(${said})`);
  }, [ready, said]);

  const address = `${url}/wake/phone.html`;
  const failed = () => latest.current.onLost("failed");
  return (
    <WebView
      ref={web}
      source={{ uri: address }}
      originWhitelist={[new URL(url).origin]}
      onShouldStartLoadWithRequest={(to) => to.url === address}
      onMessage={(e) => {
        const news = read(e.nativeEvent.data);
        if (!news) return;
        if (news.kind === "page") return setPage(true);
        if (news.kind === "ready") setReady(true);
        latest.current.onNews(news);
      }}
      onError={failed}
      onHttpError={failed}
      onRenderProcessGone={failed}
      onContentProcessDidTerminate={failed}
      mediaPlaybackRequiresUserAction={false}
      allowsInlineMediaPlayback
      setSupportMultipleWindows={false}
      allowFileAccess={false}
      domStorageEnabled={false}
      thirdPartyCookiesEnabled={false}
      sharedCookiesEnabled={false}
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      pointerEvents="none"
      style={styles.unseen}
      containerStyle={styles.unseen}
    />
  );
}

const styles = StyleSheet.create({
  // Seen by nobody, and still on the screen: both systems slow down a page that is not.
  unseen: { position: "absolute", width: 1, height: 1, opacity: 0.01, flex: 0 },
});
