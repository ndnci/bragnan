"use client";

// WebGL renderer for the presence sphere. Loaded lazily (next/dynamic, no SSR).
// Performance guards: DPR capped at 1.5, frame rate capped (30 fps), rendering paused when the
// tab is hidden or the sphere is off-screen, single static frame under reduced motion.

import { Canvas, useFrame, useThree } from "@react-three/fiber";
import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import type { PresenceState } from "@/lib/store";
import { fragmentShader, vertexShader } from "./shaders";
import { palettes, sphereTargets, type SphereTheme } from "./states";

const FPS = 30;

type Uniforms = ReturnType<typeof makeUniforms>;

function makeUniforms() {
  return {
    uTime: { value: 0 },
    uEnergy: { value: 0.15 },
    uPulse: { value: 0 },
    uDim: { value: 0 },
    uStateMix: { value: 0 },
    uBase0: { value: new THREE.Color() },
    uBase1: { value: new THREE.Color() },
    uBase2: { value: new THREE.Color() },
    uBase3: { value: new THREE.Color() },
    uLine: { value: new THREE.Vector4() },
    uMajor: { value: new THREE.Vector4() },
    uHigh: { value: new THREE.Vector4() },
    uRim: { value: new THREE.Vector4() },
    uDotHsl: { value: new THREE.Vector3() },
    uState: { value: new THREE.Color() },
  };
}

/** Uniforms are mutated through the material (three.js convention), never through React state. */
function uniformsOf(mesh: THREE.Mesh | null): Uniforms | null {
  const mat = mesh?.material as THREE.ShaderMaterial | undefined;
  return (mat?.uniforms as Uniforms | undefined) ?? null;
}

interface Props {
  state: PresenceState;
  theme: SphereTheme;
  reducedMotion: boolean;
}

function Orb({ state, theme, reducedMotion }: Props) {
  const mesh = useRef<THREE.Mesh>(null);
  const uniforms = useMemo(() => makeUniforms(), []);

  const target = sphereTargets[state];
  const pal = palettes[theme];
  const stateColor = target.state === "accent" ? pal.accentState : pal[target.state];

  useEffect(() => {
    const u = uniformsOf(mesh.current);
    if (!u) return;
    [u.uBase0, u.uBase1, u.uBase2, u.uBase3].forEach((c, i) => c.value.fromArray([...pal.base[i]!]));
    u.uLine.value.fromArray([...pal.line]);
    u.uMajor.value.fromArray([...pal.major]);
    u.uHigh.value.fromArray([...pal.high]);
    u.uRim.value.fromArray([...pal.rim]);
    u.uDotHsl.value.fromArray([...pal.dotHsl]);
  }, [pal]);

  useFrame((_, delta) => {
    const uniforms = uniformsOf(mesh.current);
    if (!uniforms) return;
    const dt = Math.min(delta, 0.1);
    const ease = reducedMotion ? 1 : 1 - Math.exp(-dt * 3);
    uniforms.uTime.value += reducedMotion ? 0 : dt * (0.6 + target.energy);
    uniforms.uEnergy.value += (target.energy - uniforms.uEnergy.value) * ease;
    uniforms.uPulse.value += (target.pulse - uniforms.uPulse.value) * ease;
    uniforms.uDim.value += (target.dim - uniforms.uDim.value) * ease;
    uniforms.uStateMix.value += (target.stateMix - uniforms.uStateMix.value) * ease;
    const c = uniforms.uState.value as THREE.Color;
    c.r += (stateColor[0] - c.r) * ease;
    c.g += (stateColor[1] - c.g) * ease;
    c.b += (stateColor[2] - c.b) * ease;
    if (mesh.current && !reducedMotion) mesh.current.rotation.y += dt * target.spin;
  });

  return (
    <mesh ref={mesh} rotation={[0.35, 0, 0.12]}>
      <icosahedronGeometry args={[1, 48]} />
      <shaderMaterial uniforms={uniforms} vertexShader={vertexShader} fragmentShader={fragmentShader} />
    </mesh>
  );
}

/** Drives `invalidate()` at a capped rate only while visible. */
function FrameDriver({ active, stateKey }: { active: boolean; stateKey: string }) {
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => {
    if (!active) {
      // Reduced motion / hidden: render a few frames so state colors settle, then stop.
      let n = 0;
      const id = setInterval(() => {
        invalidate();
        if (++n > 3) clearInterval(id);
      }, 60);
      return () => clearInterval(id);
    }
    let raf = 0;
    let last = 0;
    const tick = (now: number) => {
      if (now - last >= 1000 / FPS) {
        last = now;
        invalidate();
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [active, invalidate, stateKey]);
  return null;
}

export default function SphereCanvas(props: Props) {
  const host = useRef<HTMLDivElement>(null);
  const visible = useVisibility(host);
  const active = visible && !props.reducedMotion;
  return (
    <div ref={host} className="absolute inset-0" aria-hidden="true">
      <Canvas
        frameloop="demand"
        dpr={[1, 1.5]}
        camera={{ position: [0, 0, 2.55], fov: 45 }}
        gl={{ antialias: true, alpha: true, powerPreference: "low-power" }}
        style={{ borderRadius: "50%" }}
      >
        <Orb {...props} />
        <FrameDriver active={active} stateKey={`${props.state}-${props.theme}`} />
      </Canvas>
    </div>
  );
}

function useVisibility(ref: React.RefObject<HTMLElement | null>) {
  const [onScreen, setOnScreen] = useState(true);
  const [pageVisible, setPageVisible] = useState(true);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => setOnScreen(Boolean(e?.isIntersecting)), {
      threshold: 0.01,
    });
    io.observe(el);
    const onVis = () => setPageVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVis);
    onVis();
    return () => {
      io.disconnect();
      document.removeEventListener("visibilitychange", onVis);
    };
  }, [ref, setOnScreen, setPageVisible]);
  return onScreen && pageVisible;
}
