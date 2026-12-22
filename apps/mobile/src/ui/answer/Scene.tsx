import Slider from "@react-native-community/slider";
import { useEffect, useMemo, useRef, useState } from "react";
import { ActivityIndicator, Alert, PanResponder, StyleSheet, useColorScheme, View } from "react-native";
import Svg, { Polygon } from "react-native-svg";
import { useTranslations } from "use-intl";
import {
  boundsOf,
  clock,
  duration,
  facesOf,
  FIRST_LOOK,
  modelKind,
  moved,
  readScene,
  readStl,
  saidOf,
  SCENE_FILE,
  type Look,
  type Scene as Bodies,
} from "@bragnan/client/scene";
import type { SceneView } from "@bragnan/client/views";
import { openFile, readBytes } from "@/native";
import { useApp } from "@/state";
import { useTheme } from "../theme";
import { Act, Frame, Small, useWidth } from "./parts";

/** A file as something this phone can draw; "large" is for another app. */
function useBodies(file: string | undefined): Bodies | "reading" | "gone" | "large" {
  const { session } = useApp();
  const [read, setRead] = useState<Bodies | "reading" | "gone" | "large">("reading");
  useEffect(() => {
    if (!file || !session) return;
    let here = true;
    const load = async () => {
      const bytes = await readBytes(session, file, SCENE_FILE.bytes);
      if (!bytes) return "gone";
      const kind = modelKind(new Uint8Array(bytes, 0, Math.min(64, bytes.byteLength)));
      if (kind === "glb") return "large";
      return (kind === "stl" ? readStl(bytes) : readScene(new TextDecoder().decode(bytes))) ?? "large";
    };
    load().then(
      (found) => here && setRead(found),
      () => here && setRead("gone"),
    );
    return () => {
      here = false;
    };
  }, [file, session]);
  return read;
}

/**
 * A scene drawn by the phone itself (ADR-0112): a finger that slides turns it around, and it plays
 * when it moves. It never starts by itself.
 */
export function Scene({ title, bodies, fps, file }: SceneView) {
  const t = useTranslations("views.scene");
  const theme = useTheme();
  const dark = useColorScheme() === "dark";
  const { session } = useApp();
  const written = useMemo(() => (bodies ? { bodies, fps } : undefined), [bodies, fps]);
  const read = useBodies(written ? undefined : file);
  const scene = written ?? (typeof read === "object" ? read : undefined);
  const bounds = useMemo(() => (scene ? boundsOf(scene) : null), [scene]);
  const lasts = scene ? duration(scene) : 0;

  const [width, measure] = useWidth();
  const height = Math.round(width * 0.66);
  const [look, setLook] = useState<Look>(FIRST_LOOK);
  const [moment, setMoment] = useState(0);
  const [playing, setPlaying] = useState(false);

  useEffect(() => {
    if (!playing) return;
    let last = Date.now();
    const timer = setInterval(() => {
      const now = Date.now();
      const passed = (now - last) / 1000;
      last = now;
      setMoment((m) => Math.min(lasts, m + passed));
    }, 50);
    return () => clearInterval(timer);
  }, [playing, lasts]);
  const ended = moment >= lasts;
  if (playing && ended) setPlaying(false);

  const from = useRef({ x: 0, y: 0 });
  const [hand] = useState(() =>
    PanResponder.create({
      // Up and down is for the page; it turns once the finger goes sideways.
      onMoveShouldSetPanResponder: (_, g) => Math.abs(g.dx) > 8 && Math.abs(g.dx) > Math.abs(g.dy),
      onPanResponderGrant: () => {
        from.current = { x: 0, y: 0 };
      },
      onPanResponderMove: (_, g) => {
        const [x, y] = [g.dx - from.current.x, g.dy - from.current.y];
        from.current = { x: g.dx, y: g.dy };
        setLook((l) => moved(l, -x * 0.011, y * 0.008));
      },
      onPanResponderTerminationRequest: () => false,
    }),
  );

  const faces =
    scene && bounds && width > 0 ? facesOf(scene, moment, look, bounds, [width, height], dark) : [];
  const away = read === "large" || faces === null;
  const open = () => {
    if (session && file)
      openFile(session, file, title ?? t("title")).catch((e: Error) => Alert.alert(e.message));
  };
  const said = [title ?? t("title"), ...(scene ? saidOf(scene) : [])].join(", ");
  return (
    <Frame
      title={title}
      actions={
        scene && !away ? <Act label={t("firstView")} onPress={() => setLook(FIRST_LOOK)} /> : undefined
      }
    >
      <View onLayout={measure}>
        {!scene && read === "reading" ? (
          <ActivityIndicator color={theme.accent} />
        ) : !scene && read === "gone" ? (
          <Small>{t("gone")}</Small>
        ) : away ? (
          <View>
            <Small>{t("onAnother")}</Small>
            {file && <Act label={t("open")} onPress={open} />}
          </View>
        ) : (
          <View
            accessible
            accessibilityRole="image"
            accessibilityLabel={said}
            accessibilityHint={t("turn")}
            style={[styles.stage, { height, backgroundColor: theme.surface }]}
            {...hand.panHandlers}
          >
            <Svg width={width} height={height}>
              {faces.map((f, i) => (
                <Polygon key={i} points={f.points} fill={f.fill} stroke={f.fill} strokeWidth={0.6} />
              ))}
            </Svg>
          </View>
        )}
      </View>
      {lasts > 0 && !away && (
        <View style={styles.bar}>
          <Act
            label={t(playing ? "pause" : "play")}
            onPress={() => {
              if (!playing && ended) setMoment(0);
              setPlaying(!playing);
            }}
          />
          <Slider
            accessibilityLabel={t("moment")}
            accessibilityValue={{ text: clock(moment) }}
            style={styles.slider}
            value={moment}
            minimumValue={0}
            maximumValue={lasts}
            onSlidingStart={() => setPlaying(false)}
            onValueChange={(seconds) => !playing && setMoment(seconds)}
            minimumTrackTintColor={theme.accent}
            maximumTrackTintColor={theme.line}
            thumbTintColor={theme.accent}
          />
          <Small>{`${clock(moment)} / ${clock(lasts)}`}</Small>
        </View>
      )}
    </Frame>
  );
}

const styles = StyleSheet.create({
  stage: { borderRadius: 12, overflow: "hidden" },
  bar: { flexDirection: "row", alignItems: "center", gap: 10 },
  slider: { flex: 1, height: 36 },
});
