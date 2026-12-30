/**
 * What Bragnan is doing now, as a picture in the page: for the arrangements whose sphere has no room to project it
 * (ADR-0156). One picture for each action, drawn once; it moves only above the large sphere.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { StyleSheet, useColorScheme, View } from "react-native";
import { GLView, type ExpoWebGLRenderingContext } from "expo-gl";
import { Mesh, MeshBasicMaterial, OrthographicCamera, PlaneGeometry, Scene, WebGLRenderer } from "three";
import type { RunView } from "@bragnan/client";
import { GlInk } from "@bragnan/presence/glInk";
import { HEIGHT, Pen, WIDTH } from "@bragnan/presence/pen";
import { drawScenes, inksOf } from "@bragnan/presence/projection";
import type { Scene as Doing } from "@bragnan/presence/scenes";
import { useTint } from "@/accent";
import { useTheme } from "@/ui/theme";
import { rendererOn } from "./renderer";
import { useActs } from "./useProjected";

const NOTHING = { picture: null, ratio: WIDTH / HEIGHT };

export function LivePreview({ view, wished }: { view: RunView; wished: boolean }) {
  const theme = useTheme();
  const page = useColorScheme() === "dark" ? "dark" : "light";
  const tint = useTint();
  const inks = useMemo(() => inksOf(page, tint), [page, tint]);
  const scenes = useActs(view, wished)
    .map((act) => act.scene)
    .join(" ");
  const draw = useRef<((scenes: string, colours: typeof inks) => void) | null>(null);
  const latest = useRef({ scenes, inks });
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    latest.current = { scenes, inks };
    draw.current?.(scenes, inks);
  });
  if (!scenes || failed) return null;
  const start = (gl: ExpoWebGLRenderingContext) => {
    try {
      draw.current = painter(gl);
      draw.current(latest.current.scenes, latest.current.inks);
    } catch (e) {
      if (__DEV__) console.warn(e);
      setFailed(true);
    }
  };
  return (
    <View
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={[styles.frame, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      <GLView style={styles.picture} onContextCreate={start} msaaSamples={2} />
    </View>
  );
}

/** Draws the picture of these actions on the view. */
function painter(gl: ExpoWebGLRenderingContext) {
  const renderer: WebGLRenderer = rendererOn(gl);
  const ink = new GlInk();
  const page = new Scene();
  page.add(new Mesh(new PlaneGeometry(2, 2), new MeshBasicMaterial({ map: ink.texture, transparent: true })));
  const camera = new OrthographicCamera(-1, 1, 1, -1, -1, 1);
  return (scenes: string, colours: ReturnType<typeof inksOf>) => {
    if (!scenes) return;
    drawScenes(new Pen(ink, colours), scenes.split(" ") as Doing[], 0, NOTHING, true);
    ink.render(renderer);
    renderer.render(page, camera);
    gl.endFrameEXP();
  };
}

const styles = StyleSheet.create({
  frame: { alignSelf: "center", width: "72%", maxWidth: 260, borderWidth: 1, borderRadius: 16, padding: 10 },
  picture: { width: "100%", aspectRatio: WIDTH / HEIGHT },
});
