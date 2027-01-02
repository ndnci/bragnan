/** Another site, and code somebody pasted, on a page (ADR-0295), as on the web: away from this app and from what it knows. */
import { useEffect, useState } from "react";
import { Linking, Platform, StyleSheet, useColorScheme, View } from "react-native";
import { WebView, type WebViewMessageEvent } from "react-native-webview";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import {
  documentOf,
  frameAddress,
  namesSites,
  onlyFrame,
  policyOf,
  sandboxOf,
  SITE_ALLOW,
  SITE_SANDBOX,
} from "@bragnan/client/embeds";
import { configOf, MOST_CODE, siteAddress } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { unwrap } from "@bragnan/sdk";
import { useSaveTile, type Page, type PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { Icon } from "../icons";
import { Button, Field, Note, Notice, Toggle } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";

/** The height of a row of the page, as the web has it on a narrow screen. */
const ROW = 56;
/** A site takes no more than this many: the page around it can still be moved. */
const SITE_ROWS = 9;

const opens = (url: string) => void Linking.openURL(url).catch(() => undefined);
const quoted = (text: string) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;");

/**
 * Said by the code at its end, on Android: whether it is taller than its place. A frame that keeps every movement of the
 * finger would stop the page under it, so it has them only when it has something to scroll. Nothing else it says is heard.
 */
const TALL = "taller";
const MEASURE = `<script>(() => {
  const root = document.documentElement;
  const say = () => window.ReactNativeWebView?.postMessage(root.scrollHeight > innerHeight + 1 ? "${TALL}" : "");
  new ResizeObserver(say).observe(root);
  addEventListener("resize", say);
  addEventListener("load", say);
})()</script>`;

/**
 * A page that holds one frame and nothing else. What is in the frame has the walls it has on the web: neither the session, nor
 * the microphone this app may use. Without `measured`, it has no way to talk to this app at all.
 */
function Framed({
  frame,
  base,
  height,
  measured = false,
}: {
  frame: string;
  base: string;
  height: number;
  measured?: boolean;
}) {
  const [tall, setTall] = useState(false);
  const page = `<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="strict-origin-when-cross-origin"><meta name="color-scheme" content="light dark">
<style>html,body{margin:0;height:100%;background:transparent}iframe{display:block;border:0;width:100%;height:100%}</style>
${frame}`;
  return (
    <WebView
      source={{ html: page, baseUrl: base }}
      originWhitelist={["*"]}
      onShouldStartLoadWithRequest={(to) => {
        if (
          to.isTopFrame === false ||
          to.url.startsWith("about:") ||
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
      allowFileAccess={false}
      geolocationEnabled={false}
      sharedCookiesEnabled={false}
      incognito
      nestedScrollEnabled={!measured || tall}
      {...(measured && {
        onMessage: ({ nativeEvent }: WebViewMessageEvent) => setTall(nativeEvent.data === TALL),
      })}
      style={styles.page}
      containerStyle={[styles.frame, { height }]}
    />
  );
}

function Code({ code, outside, height }: { code: string; outside: boolean; height: number }) {
  const dark = useColorScheme() === "dark";
  const measured = Platform.OS === "android";
  const inside = documentOf(measured ? code + MEASURE : code, { dark, policy: policyOf(outside) });
  // Android says nothing of a frame that goes elsewhere by itself: its page forbids it. iOS asks before each.
  const stays =
    measured && !outside ? `<meta http-equiv="content-security-policy" content="frame-src 'none'">` : "";
  return (
    <Framed
      base="about:blank"
      height={height}
      measured={measured}
      frame={`${stays}<iframe sandbox="${sandboxOf(outside)}" srcdoc="${quoted(inside)}"></iframe>`}
    />
  );
}

/** Whether somebody said yes or no to other sites, kept with the widget. */
export function useAnswer(page: Page, tile: PageTile) {
  const save = useSaveTile();
  return {
    save,
    give: (outside: boolean) =>
      save.mutate({
        page: page.id,
        tile: tile.id,
        config: { ...configOf(tile.config), outside } as object as Record<string, never>,
      }),
  };
}

/** Turned off by an administrator since it was added: nothing of it runs. */
export function useOff(feature = "page_embeds") {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) }).data;
  return !!me && !me.features?.includes(feature);
}

export function SiteTile({ page, tile, tone }: { page: Page; tile: PageTile; tone: string }) {
  const t = useTranslations("shared.pages.site");
  const tm = useTranslations("views.media");
  const theme = useTheme();
  const { session } = useApp();
  const answer = useAnswer(page, tile);
  const config = configOf(tile.config);
  const url = siteAddress(config.url ?? "");
  const off = useOff();
  if (off) return <Note>{t("off")}</Note>;
  if (!url) return null;
  const site = siteOf(url);
  const mine = session?.instance.url;
  if (config.outside && !(mine && new URL(mine).hostname === new URL(url).hostname))
    return (
      <View style={styles.field}>
        <Framed
          base={mine ?? "about:blank"}
          height={Math.min(tile.h, SITE_ROWS) * ROW}
          frame={`<iframe src="${quoted(url)}" sandbox="${SITE_SANDBOX}" allow="${SITE_ALLOW}" allowfullscreen></iframe>`}
        />
        <Button small kind="neutral" label={tm("open", { name: site })} onPress={() => opens(url)} />
      </View>
    );
  return (
    <View style={styles.rest}>
      <View style={[styles.mark, { backgroundColor: mix(tone, theme.surface, 0.14) }]}>
        <Icon name="web" color={tone} size={28} />
      </View>
      <Text style={[styles.name, { color: theme.text }]}>{url}</Text>
      {config.outside ? (
        <Note>{t("here")}</Note>
      ) : (
        <>
          <Note>{t(page.access === "see" ? "waitsOther" : "waits", { site })}</Note>
          {page.access !== "see" && (
            <Button small label={t("show")} busy={answer.save.isPending} onPress={() => answer.give(true)} />
          )}
        </>
      )}
    </View>
  );
}

export function HtmlTile({ page, tile }: { page: Page; tile: PageTile }) {
  const t = useTranslations("shared.pages.html");
  const answer = useAnswer(page, tile);
  const ts = useTranslations("shared.pages.site");
  const { html = "", outside } = configOf(tile.config);
  const off = useOff();
  if (off) return <Note>{ts("off")}</Note>;
  return (
    <View style={styles.field}>
      <Code
        key={`${outside} ${html}`}
        code={html}
        outside={outside === true}
        height={Math.max(2, tile.h) * ROW}
      />
      {/* Asked once: a no is kept too. */}
      {outside === undefined && page.access !== "see" && namesSites(html) && (
        <>
          <Note>{t("asks")}</Note>
          <View style={styles.acts}>
            <Button
              small
              kind="neutral"
              label={t("no")}
              disabled={answer.save.isPending}
              onPress={() => answer.give(false)}
            />
            <Button small label={t("yes")} busy={answer.save.isPending} onPress={() => answer.give(true)} />
          </View>
        </>
      )}
    </View>
  );
}

/** What is typed, once somebody stops for a moment. */
function useSettled<T>(value: T, pause: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), pause);
    return () => clearTimeout(timer);
  }, [value, pause]);
  return settled;
}

export function SiteFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.site");
  const tt = useTranslations("shared.pages.tile");
  const api = useApi();
  const { session, demo } = useApp();
  const typed = config.url ?? "";
  const address = frameAddress(typed);
  const mine = session && new URL(session.instance.url).hostname;
  const here = !!address && new URL(address).hostname === mine;
  const asked = useSettled(here ? null : address, 600);
  const framing = useQuery({
    queryKey: ["framing", asked],
    enabled: !!asked && !demo,
    staleTime: Infinity,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/framing", { params: { query: { url: asked! } } })),
  });
  return (
    <View style={styles.field}>
      <Field
        label={t("url")}
        placeholder="https://"
        maxLength={4000}
        autoCapitalize="none"
        autoCorrect={false}
        keyboardType="url"
        value={typed}
        onChangeText={(url) => onChange({ url })}
      />
      <Note>{t("urlAbout")}</Note>
      {/* While it is typed, only what can no longer become an address is said to be wrong. */}
      {/^[^<]*\s/.test(typed.trim()) && !address && <Notice>{tt("linkWrong")}</Notice>}
      {here && <Notice>{t("here")}</Notice>}
      {address && asked === address && framing.data?.allowed === false && (
        <Notice>{t("refuses", { site: siteOf(address) })}</Notice>
      )}
      <Note>{t("before")}</Note>
    </View>
  );
}

export function HtmlFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.html");
  const theme = useTheme();
  const code = config.html ?? "";
  const shown = useSettled(code, 700);
  const outside = config.outside === true;
  const frame = onlyFrame(code);
  return (
    <>
      <View style={styles.field}>
        <Field
          label={t("code")}
          placeholder="<h1>…</h1>"
          multiline
          maxLength={MOST_CODE}
          autoCapitalize="none"
          autoCorrect={false}
          spellCheck={false}
          value={code}
          onChangeText={(html) => onChange({ ...config, html })}
        />
        <Note>{t("codeAbout")}</Note>
      </View>
      {frame ? (
        <Notice>{t("onlyFrame", { site: siteOf(frame) })}</Notice>
      ) : (
        namesSites(code) && !outside && <Notice>{t("names")}</Notice>
      )}
      <View style={styles.line}>
        <View style={styles.said}>
          <Text style={[styles.label, { color: theme.text }]}>{t("outside")}</Text>
          <Note>{t("outsideAbout")}</Note>
        </View>
        <Toggle
          label={t("outside")}
          value={outside}
          onChange={(on) => onChange({ ...config, outside: on })}
        />
      </View>
      {shown.trim() !== "" && (
        <View style={[styles.preview, { borderColor: theme.line }]}>
          <Code key={`${outside} ${shown}`} code={shown} outside={outside} height={220} />
        </View>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  field: { gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  said: { flex: 1, gap: 2 },
  label: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  acts: { flexDirection: "row", gap: 8 },
  rest: { alignItems: "center", gap: 10, paddingVertical: 10 },
  mark: { width: 56, height: 56, borderRadius: 18, alignItems: "center", justifyContent: "center" },
  name: { fontSize: 14, lineHeight: 20, fontWeight: "600", textAlign: "center" },
  frame: { flex: 0, width: "100%", borderRadius: 12, overflow: "hidden" },
  page: { backgroundColor: "transparent" },
  preview: { borderWidth: 1, borderRadius: 14, overflow: "hidden" },
});
