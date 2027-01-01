/** Messages, as in a messenger: what was asked with its tail on the person's side, what the sphere says on its own. */
import { type ReactNode, useEffect, useState } from "react";
import { AccessibilityInfo, Alert, I18nManager, Pressable, ScrollView, StyleSheet, View } from "react-native";
import * as Clipboard from "expo-clipboard";
import Svg, { Path } from "react-native-svg";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { isTerminal, type RunView } from "@bragnan/client/run";
import type { OtherRequest } from "@bragnan/client/urgent";
import { unwrap } from "@bragnan/sdk";
import { useLayout } from "@/layout";
import { useApi } from "@/state";
import { Icon } from "../icons";
import { Sheet } from "../Sheet";
import { mix, overSky, useTheme } from "../theme";
import { CompareModels } from "./CompareModels";
import { FirstNote } from "./FirstNote";
import { Marks } from "./Marks";
import { MessageVersions, type Versions } from "./MessageVersions";
import { MessageMenu, type Again } from "./MessageMenu";
import { Text } from "@/ui/Text";

/** How far the tail goes out of the bubble. */
const OUT = 7;

function Tail({ color, side }: { color: string; side: "start" | "end" }) {
  const left = (side === "start") !== I18nManager.isRTL;
  return (
    <Svg
      width={20}
      height={18}
      viewBox="0 0 20 18"
      style={[
        styles.tail,
        side === "start" ? { start: -OUT } : { end: -OUT },
        left && { transform: [{ scaleX: -1 }] },
      ]}
    >
      {/* The same as .run-question::after on the web (globals.css). */}
      <Path d="M13 0c0 8 2 13.5 7 17.5-6 1-12.5 0-16.5-2.7L0 16.5V0Z" fill={color} />
    </Svg>
  );
}

/** Above the words of a request that another one handed over (ADR-0173): the person did not write them. */
function HandedBy({ by }: { by: OtherRequest }) {
  const t = useTranslations("shared.together");
  const theme = useTheme();
  const router = useRouter();
  if (!by.request)
    return (
      <Text style={[styles.handed, overSky(theme), { color: theme.muted }]}>{t("handedByUnnamed")}</Text>
    );
  return (
    <Text
      accessibilityRole="link"
      onPress={() => router.push({ pathname: "/answer/[id]", params: { id: by.id } })}
      suppressHighlighting
      style={[styles.handed, overSky(theme), { color: theme.muted }]}
    >
      {t.rich("handedBy", {
        request: by.request,
        link: (words) => <Text style={{ color: theme.accent }}>{words}</Text>,
      })}
    </Text>
  );
}

/** The lists of requests cut the longest questions there. */
const CUT = 300;

/** What was asked, with the menu of what can be done with it, which pressing the message for a moment opens too. */
export function Asked({
  id,
  view,
  onDeleted,
  again,
  onEdit,
  edited = false,
  onCompared,
  versions,
  handedBy,
  children,
}: {
  /** The request. */
  id: string;
  /** How it goes; null until it is known. */
  view: RunView | null;
  /** The request is no more: something else takes its place. The conversation hears of it by itself (`useDeleted`). */
  onDeleted?: () => void;
  /** Launches the request again; none while nothing is known of how it ended. */
  again?: Again;
  /** Takes it back where messages are written, to change it. */
  onEdit?: () => void;
  /** It is being changed there. */
  edited?: boolean;
  /** Other models answer it too: the requests of their answers. Not there where it is turned off. */
  onCompared?: (ids: string[]) => void;
  versions?: Versions;
  /** The request that wrote these words instead of the person. */
  handedBy?: OtherRequest | null;
  children: string;
}) {
  const t = useTranslations("shared.reading");
  const tm = useTranslations("shared.message");
  const tc = useTranslations("common");
  const tv = useTranslations("views");
  const [menu, setMenu] = useState(false);
  const [comparing, setComparing] = useState(false);
  const theme = useTheme();
  const api = useApi();
  const busy = !view || !isTerminal(view.phase);
  /** The mark of the menu says for a moment that it is copied. */
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const over = setTimeout(() => setCopied(false), 2500);
    return () => clearTimeout(over);
  }, [copied]);
  const cut = [...children].length >= CUT;
  /** All of what was asked, once it is shown in its sheet. */
  const [whole, setWhole] = useState<string>();
  const read = async () => {
    if (!cut) return children;
    return (await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } }))).question ?? children;
  };
  const show = async () => {
    try {
      setWhole(await read());
    } catch {
      Alert.alert(tm("yours"), tc("error"));
    }
  };
  const copy = async () => {
    try {
      await Clipboard.setStringAsync(await read());
      setCopied(true);
      AccessibilityInfo.announceForAccessibility(t("copied"));
    } catch {
      Alert.alert(t("asked"), t("failed"));
    }
  };
  return (
    <>
      {handedBy && <HandedBy by={handedBy} />}
      <Marks id={id} view={view} />
      <View style={[styles.sent, (versions?.all.length ?? 0) > 1 && styles.sentOver]}>
        <View style={styles.under}>
          {versions && <MessageVersions id={id} {...versions} />}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={tm("options")}
            hitSlop={6}
            onPress={() => setMenu(true)}
            style={({ pressed }) => [styles.options, overSky(theme), { opacity: pressed ? 0.5 : 1 }]}
          >
            <Icon name={copied ? "check" : "more"} color={copied ? theme.accent : theme.muted} size={18} />
          </Pressable>
        </View>
        {/* Files alone, or the part of a helper, which nobody wrote here: no empty message. */}
        {children.trim() !== "" && (
          <Pressable
            accessible={cut}
            accessibilityRole={cut ? "button" : undefined}
            accessibilityLabel={cut ? children : undefined}
            accessibilityHint={cut ? tm("whole") : undefined}
            onPress={cut ? () => void show() : undefined}
            onLongPress={() => setMenu(true)}
            style={[
              styles.bubble,
              styles.asked,
              { backgroundColor: theme.accent },
              edited && [styles.edited, { outlineColor: theme.accent }],
            ]}
          >
            <Text style={[styles.question, { color: theme.accentText }]}>{children}</Text>
            <Tail color={theme.accent} side="end" />
          </Pressable>
        )}
        <MessageMenu
          runId={id}
          open={menu}
          busy={busy}
          onWhole={cut ? () => void show() : undefined}
          onCopy={() => void copy()}
          again={again}
          onEdit={onEdit}
          onCompare={onCompared && (() => setComparing(true))}
          onDeleted={onDeleted}
          onClose={() => setMenu(false)}
        />
        {onCompared && comparing && (
          <CompareModels
            runId={id}
            onStarted={onCompared}
            onGo={(to) => {
              setComparing(false);
              versions?.onGo(to);
            }}
            onClose={() => setComparing(false)}
          />
        )}
        <Sheet
          open={whole !== undefined}
          title={tm("yours")}
          close={tv("close")}
          onClose={() => setWhole(undefined)}
        >
          <ScrollView style={styles.whole}>
            <Text selectable style={[styles.question, { color: theme.text }]}>
              {whole}
            </Text>
          </ScrollView>
        </Sheet>
      </View>
      {busy && !handedBy && <FirstNote runId={id} />}
    </>
  );
}

/** Beside the small sphere, or in its place where there is none: two lines at most, and all of it once touched, or at once with
 *  `open`. `children`: what can be done about it. */
export function Said({
  text,
  tone,
  open = false,
  children,
}: {
  text: string;
  tone: string;
  open?: boolean;
  children?: ReactNode;
}) {
  const theme = useTheme();
  const { sphere } = useLayout();
  /** The words that are shown whole: others that follow are short again. */
  const [whole, setWhole] = useState<string>();
  const color = mix(tone, theme.surface, 0.08);
  return (
    <View style={[styles.bubble, styles.said, { backgroundColor: color }]}>
      <Text
        accessibilityLiveRegion="polite"
        numberOfLines={open || whole === text ? undefined : 2}
        onPress={() => setWhole(whole === text ? undefined : text)}
        suppressHighlighting
        style={[styles.words, { color: theme.text }]}
      >
        {text}
      </Text>
      {children}
      {sphere && <Tail color={color} side="start" />}
    </View>
  );
}

const styles = StyleSheet.create({
  bubble: { borderRadius: 20, paddingHorizontal: 14 },
  sent: { flexDirection: "row", alignItems: "center", alignSelf: "flex-end", maxWidth: "100%" },
  // The way to its other versions is under the message: beside it, it would take the width of the words.
  sentOver: { flexDirection: "column-reverse", alignItems: "flex-end" },
  under: { flexDirection: "row", alignItems: "center", marginEnd: 4 },
  options: { width: 32, height: 32, alignItems: "center", justifyContent: "center" },
  asked: { flexShrink: 1, marginEnd: OUT, paddingVertical: 9 },
  edited: { outlineWidth: 2, outlineStyle: "solid", outlineOffset: 2 },
  question: { fontSize: 16, lineHeight: 22 },
  whole: { maxHeight: 420 },
  said: {
    alignSelf: "flex-start",
    maxWidth: "100%",
    minHeight: 40,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingVertical: 3,
  },
  // Away from the round corner of what scrolls, which would cut its first letter.
  handed: {
    alignSelf: "flex-end",
    marginStart: 14,
    marginEnd: OUT,
    marginTop: 4,
    paddingHorizontal: 12,
    paddingVertical: 4,
    overflow: "hidden",
    fontSize: 13,
    lineHeight: 18,
  },
  words: { flexShrink: 1, fontSize: 14, lineHeight: 17 },
  tail: { position: "absolute", bottom: 0 },
});
