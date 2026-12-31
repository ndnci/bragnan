/**
 * A terminal of the server that is open (ADR-0263). A page of the instance draws it, with the engine of the web app; it asks
 * the server nothing: what is shown and what is typed go through the app, which is the one signed in.
 */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { WebView } from "react-native-webview";
import { useTranslations } from "use-intl";
import { follow } from "@bragnan/client";
import {
  endOf,
  KEYS,
  readPage,
  type TerminalEnd,
  type TerminalKey,
  typedPath,
  Typing,
  withCtrl,
} from "@bragnan/client/serverTerminal";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Notice } from "@/ui/kit";
import { TerminalFiles } from "@/ui/TerminalFiles";

const ROW: readonly TerminalKey[] = ["esc", "tab", "left", "up", "down", "right"];
const SIGNS: Partial<Record<TerminalKey, string>> = { left: "←", up: "↑", down: "↓", right: "→" };

const isOver = (e: unknown) => e instanceof ApiError && (e.status === 404 || e.status === 403);

export function TerminalPage({
  id,
  back,
  onEnd,
}: {
  id: string;
  /** It was open before this screen: what it showed is written again first. */
  back: boolean;
  onEnd: (why: TerminalEnd) => void;
}) {
  const t = useTranslations("shared.serverTerminal");
  const tc = useTranslations("common");
  const api = useApi();
  const { session, streaming } = useApp();
  const web = useRef<ComponentRef<typeof WebView>>(null);
  const [page, setPage] = useState(false);
  const [ctrl, setCtrl] = useState(false);
  const [lost, setLost] = useState(false);
  const typing = useRef<Typing | null>(null);
  const ended = useRef(onEnd);
  useEffect(() => {
    ended.current = onEnd;
  });
  const run = (code: string) => web.current?.injectJavaScript(`${code};true;`);
  const url = session?.instance.url ?? "";
  const label = JSON.stringify(t("screen"));

  useEffect(() => {
    const one = new Typing(
      (text) =>
        unwrap(api.POST("/api/v1/admin/terminal/{id}/typed", { params: { path: { id } }, body: { text } })),
      (e) => (isOver(e) ? ended.current("closed") : setLost(true)),
    );
    typing.current = one;
    return () => one.stop();
  }, [api, id]);

  useEffect(() => {
    if (!page || !session) return;
    const left = new AbortController();
    let over = false;
    run(`bragnan.label(${label})`);
    if (back) run("bragnan.back()");
    void follow(
      `${session.instance.url}/api/v1/admin/terminal/${id}/shown`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        if (e.event === "text") run(`bragnan.show(${JSON.stringify(e.data)})`);
        else if (e.event === "end") {
          over = true;
          ended.current(endOf(e.data));
        }
      },
      { f: streaming, signal: left.signal, stop: () => over },
      // Refused for good: it ended while the connection was lost.
    ).finally(() => {
      if (!left.signal.aborted && !over) ended.current("closed");
    });
    return () => left.abort();
  }, [page, session, streaming, id, back, label]);

  const type = (text: string) => {
    setLost(false);
    typing.current?.type(ctrl ? withCtrl(text) : text);
    setCtrl(false);
  };
  const close = () =>
    Alert.alert(t("sure.title"), t("sure.what"), [
      { text: tc("cancel"), style: "cancel" },
      {
        text: t("close"),
        style: "destructive",
        onPress: () => {
          void unwrap(api.DELETE("/api/v1/admin/terminal/{id}", { params: { path: { id } } })).catch(
            () => undefined,
          );
          onEnd("closed");
        },
      },
    ]);

  const address = `${url}/terminal/phone.html`;
  return (
    <View style={styles.fill}>
      <WebView
        ref={web}
        source={{ uri: address }}
        originWhitelist={[new URL(url).origin]}
        onShouldStartLoadWithRequest={(to) => to.url === address}
        onMessage={(e) => {
          const said = readPage(e.nativeEvent.data);
          if (!said) return;
          if (said.kind === "page") return setPage(true);
          if (said.kind === "typed") return type(said.text);
          void unwrap(
            api.POST("/api/v1/admin/terminal/{id}/size", {
              params: { path: { id } },
              body: { cols: said.cols, rows: said.rows },
            }),
          ).catch(() => undefined);
        }}
        keyboardDisplayRequiresUserAction={false}
        hideKeyboardAccessoryView
        setSupportMultipleWindows={false}
        allowFileAccess={false}
        domStorageEnabled={false}
        thirdPartyCookiesEnabled={false}
        sharedCookiesEnabled={false}
        textZoom={100}
        style={styles.screen}
        containerStyle={styles.around}
      />
      {lost && <Notice tone="danger">{t("notSent")}</Notice>}
      <View accessibilityLabel={t("keys.label")} style={styles.keys}>
        <Button
          small
          kind={ctrl ? "primary" : "neutral"}
          label={t("keys.ctrl")}
          onPress={() => {
            setCtrl(!ctrl);
            run("bragnan.focus()");
          }}
        />
        {ROW.map((key) => (
          <Button
            key={key}
            small
            kind="neutral"
            label={SIGNS[key] ?? t(`keys.${key}`)}
            accessibilityLabel={t(`keys.${key}`)}
            onPress={() => run(`bragnan.key(${JSON.stringify(KEYS[key])})`)}
          />
        ))}
      </View>
      <View style={styles.ends}>
        <View style={styles.files}>
          <TerminalFiles
            id={id}
            onThere={(path) => {
              const typed = typedPath(path);
              if (typed) run(`bragnan.paste?.(${JSON.stringify(typed)})`);
            }}
          />
        </View>
        <Button small kind="light" icon="stop" label={t("close")} onPress={close} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, gap: 10 },
  around: { flex: 1, borderRadius: 12, overflow: "hidden" },
  // The colour of the page, before it is there.
  screen: { flex: 1, backgroundColor: "#10141b" },
  ends: { flexDirection: "row", alignItems: "flex-start", justifyContent: "space-between", gap: 10 },
  files: { flex: 1, alignItems: "flex-start" },
  keys: { flexDirection: "row", flexWrap: "wrap", gap: 6 },
});
