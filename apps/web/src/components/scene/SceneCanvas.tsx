"use client";

// A scene of an answer or of a file, drawn by the graphics card (ADR-0112). Loaded lazily, and only
// while it is on screen: a browser keeps a few WebGL contexts, and an answer may hold several scenes.
// A picture is drawn when something changes, never otherwise.

import { Canvas, useFrame, useThree } from "@react-three/fiber";
import {
  colorOf,
  duration,
  eyeOf,
  FIELD,
  framingOf,
  poseAt,
  sizesOf,
  tileColor,
  type Body,
  type Bounds,
  type Look,
  type Scene,
} from "@bragnan/client/scene";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { STLLoader } from "three/examples/jsm/loaders/STLLoader.js";

export type Model = { kind: "glb" | "stl"; bytes: ArrayBuffer };
export interface SceneCanvasProps {
  scene?: Scene;
  model?: Model;
  look: Look;
  dark: boolean;
  /** The moment shown, in seconds; moved on here while it plays. */
  timeRef: RefObject<number>;
  playing: boolean;
  /** Said from time to time while it plays, and when it reaches the end. */
  onTime: (seconds: number) => void;
  /** What a model holds, once read: how long its movement lasts. */
  onReady: (seconds: number) => void;
  onBroken: () => void;
}

interface Drawn {
  object: THREE.Object3D;
  /** What has to be seen at a moment: a robot that crosses its ground is followed. */
  bounds: (seconds: number) => Bounds;
  seconds: number;
  show: (seconds: number) => void;
}

/** The mesh of a body, z up like the scene. */
function geometryOf(body: Body): THREE.BufferGeometry {
  const [a, b, c] = sizesOf(body);
  const upright = (g: THREE.BufferGeometry) => g.rotateX(Math.PI / 2);
  switch (body.shape) {
    case "box":
      return new THREE.BoxGeometry(a, b, c);
    case "sphere":
      return new THREE.SphereGeometry(a, 32, 20);
    case "cylinder":
      return upright(new THREE.CylinderGeometry(a, a, b, 40));
    case "cone":
      return upright(new THREE.ConeGeometry(a, b, 40));
    case "capsule":
      return upright(new THREE.CapsuleGeometry(a, b, 10, 28));
    case "plane":
      return new THREE.PlaneGeometry(a, b);
    case "mesh": {
      const g = new THREE.BufferGeometry();
      g.setAttribute("position", new THREE.Float32BufferAttribute((body.points ?? []).flat(), 3));
      g.setIndex((body.faces ?? []).flat());
      // Triangles do not share their corners: edges stay sharp.
      const apart = g.toNonIndexed();
      g.dispose();
      apart.computeVertexNormals();
      return apart;
    }
  }
}

const matter = (color: string) =>
  new THREE.MeshStandardMaterial({ color, roughness: 0.65, metalness: 0.05, side: THREE.DoubleSide });

/** A ground in squares, so that one sees how fast what crosses it goes. */
function squares(body: Body, tile: number, color: string, dark: boolean): THREE.Material {
  const [wide, long] = sizesOf(body);
  const picture = document.createElement("canvas");
  picture.width = picture.height = 2;
  const pen = picture.getContext("2d")!;
  pen.fillStyle = color;
  pen.fillRect(0, 0, 2, 2);
  pen.fillStyle = tileColor(color, dark);
  pen.fillRect(0, 0, 1, 1);
  pen.fillRect(1, 1, 1, 1);
  const map = new THREE.CanvasTexture(picture);
  map.colorSpace = THREE.SRGBColorSpace;
  map.wrapS = map.wrapT = THREE.RepeatWrapping;
  map.magFilter = THREE.NearestFilter;
  map.anisotropy = 8;
  map.repeat.set(wide / tile / 2, long / tile / 2);
  const made = matter("#ffffff");
  made.map = map;
  return made;
}

function bodiesOf(scene: Scene, dark: boolean): Drawn {
  const object = new THREE.Group();
  const { at: bounds, tile } = framingOf(scene);
  const meshes = scene.bodies.map((body, i) => {
    const color = colorOf(body, i, dark);
    const made = tile && body.shape === "plane" ? squares(body, tile, color, dark) : matter(color);
    return new THREE.Mesh(geometryOf(body), made);
  });
  if (meshes.length) object.add(...meshes);
  return {
    object,
    bounds,
    seconds: duration(scene),
    show: (seconds) =>
      meshes.forEach((mesh, i) => {
        const { at, turn } = poseAt(scene.bodies[i]!, seconds, scene.fps);
        mesh.position.set(...at);
        mesh.quaternion.set(turn[1], turn[2], turn[3], turn[0]);
      }),
  };
}

const around = (object: THREE.Object3D): Bounds => {
  const box = new THREE.Box3().setFromObject(object);
  const ball = box.getBoundingSphere(new THREE.Sphere());
  return { center: ball.center.toArray(), radius: Math.max(ball.radius, 1e-6) };
};

/** A model of Files. What it names elsewhere is never fetched: only what is inside it is shown. */
async function modelOf({ kind, bytes }: Model): Promise<Drawn> {
  if (kind === "stl") {
    const geometry = new STLLoader().parse(bytes);
    if (!geometry.getAttribute("position")?.count) throw new Error("empty");
    geometry.computeVertexNormals();
    const object = new THREE.Mesh(geometry, matter("#8f8aa8"));
    const bounds = around(object);
    return { object, bounds: () => bounds, seconds: 0, show: () => undefined };
  }
  const inside = new THREE.LoadingManager();
  inside.setURLModifier((url) => (/^(blob|data):/.test(url) ? url : "data:,"));
  const { scene, animations } = await new GLTFLoader(inside).parseAsync(bytes, "");
  // glTF is y up; a scene is z up.
  const object = new THREE.Group();
  scene.rotation.x = Math.PI / 2;
  object.add(scene);
  const mixer = new THREE.AnimationMixer(scene);
  for (const clip of animations) {
    const action = mixer.clipAction(clip);
    action.setLoop(THREE.LoopOnce, 1);
    action.clampWhenFinished = true;
    action.play();
  }
  const bounds = around(object);
  return {
    object,
    bounds: () => bounds,
    seconds: animations.reduce((most, clip) => Math.max(most, clip.duration), 0),
    // From the start each time: an action that ended would not go back by itself.
    show: (seconds) => {
      for (const clip of animations) mixer.clipAction(clip).reset().play();
      mixer.setTime(seconds);
    },
  };
}

function free(object: THREE.Object3D) {
  object.traverse((o) => {
    if (!(o instanceof THREE.Mesh)) return;
    (o.geometry as THREE.BufferGeometry).dispose();
    for (const m of [o.material].flat() as THREE.Material[]) {
      for (const value of Object.values(m)) if (value instanceof THREE.Texture) value.dispose();
      m.dispose();
    }
  });
}

function Stage({
  drawn,
  look,
  timeRef,
  playing,
  onTime,
}: Pick<SceneCanvasProps, "look" | "timeRef" | "playing" | "onTime"> & { drawn: Drawn }) {
  const { get, size, invalidate } = useThree();
  const said = useRef(0);

  const aim = useCallback(() => {
    const bounds = drawn.bounds(timeRef.current);
    const { center, radius } = bounds;
    const eye = eyeOf(look, bounds, size.width / Math.max(1, size.height));
    const { camera } = get();
    camera.up.set(0, 0, 1);
    camera.position.set(...eye);
    camera.lookAt(...center);
    const lens = camera as THREE.PerspectiveCamera;
    const far = Math.hypot(eye[0] - center[0], eye[1] - center[1], eye[2] - center[2]);
    lens.fov = (FIELD * 180) / Math.PI;
    lens.near = Math.max(far - radius * 4, far / 500);
    lens.far = far + radius * 60;
    lens.updateProjectionMatrix();
  }, [get, drawn, look, size, timeRef]);
  useLayoutEffect(() => {
    aim();
    invalidate();
  }, [aim, invalidate]);

  useEffect(() => invalidate(), [playing, invalidate]);

  useFrame((_, passed) => {
    if (playing) {
      // A tab that slept does not jump to the end.
      timeRef.current = Math.min(drawn.seconds, timeRef.current + Math.min(passed, 0.1));
      said.current += passed;
      if (said.current > 0.1 || timeRef.current >= drawn.seconds) {
        said.current = 0;
        onTime(timeRef.current);
      }
      if (timeRef.current < drawn.seconds) invalidate();
    }
    drawn.show(timeRef.current);
    aim();
  });
  return <primitive object={drawn.object} />;
}

/** Draws again when the moment is chosen by hand: the frame loop only runs on demand. */
function OnDemand({ moment }: { moment: number }) {
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => invalidate(), [moment, invalidate]);
  return null;
}

export default function SceneCanvas({
  scene,
  model,
  dark,
  onReady,
  onBroken,
  moment,
  ...rest
}: SceneCanvasProps & { moment: number }) {
  const bodies = useMemo(() => (scene ? bodiesOf(scene, dark) : null), [scene, dark]);
  const [read, setRead] = useState<Drawn | null>(null);
  const drawn = bodies ?? read;

  useEffect(() => {
    if (!model) return;
    let here = true;
    modelOf(model).then(
      (made) => (here ? setRead(made) : free(made.object)),
      () => here && onBroken(),
    );
    return () => {
      here = false;
      setRead(null);
    };
  }, [model, onBroken]);

  useEffect(() => {
    if (!drawn) return;
    onReady(drawn.seconds);
    return () => free(drawn.object);
  }, [drawn, onReady]);

  return (
    <Canvas
      frameloop="demand"
      dpr={[1, 2]}
      gl={{ antialias: true, powerPreference: "low-power" }}
      aria-hidden="true"
    >
      <hemisphereLight args={["#ffffff", dark ? "#3a3750" : "#cfcbe0", 1.6]} />
      <directionalLight position={[4.5, -6, 10]} intensity={2} />
      {drawn && <Stage drawn={drawn} {...rest} />}
      <OnDemand moment={moment} />
    </Canvas>
  );
}
