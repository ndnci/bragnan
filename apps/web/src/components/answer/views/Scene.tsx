"use client";

import type { SceneView as Data } from "@bragnan/client/views";
import { useMemo } from "react";
import { SceneView } from "../../scene/SceneView";
import { Frame } from "./parts";

/** Bodies written in the answer, or a model of Files. */
export function Scene({ title, bodies, fps, file }: Data) {
  const scene = useMemo(() => (bodies ? { bodies, fps } : undefined), [bodies, fps]);
  return (
    <Frame title={title}>
      <SceneView scene={scene} file={file} label={title} />
    </Frame>
  );
}
