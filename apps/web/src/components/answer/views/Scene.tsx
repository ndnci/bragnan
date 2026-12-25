"use client";

import type { SceneView as Data } from "@bragnan/client/views";
import { useTranslations } from "next-intl";
import { useContext, useMemo } from "react";
import { SceneView } from "../../scene/SceneView";
import { Outside } from "../outside";
import { Frame } from "./parts";

/** Bodies written in the answer, or a model of Files. */
export function Scene({ title, bodies, fps, file }: Data) {
  const t = useTranslations("views");
  const outside = useContext(Outside);
  const scene = useMemo(() => (bodies ? { bodies, fps } : undefined), [bodies, fps]);
  return (
    <Frame title={title}>
      {file && outside ? (
        <span className="picture-gone">{title ?? t("picture")}</span>
      ) : (
        <SceneView scene={scene} file={file} label={title} />
      )}
    </Frame>
  );
}
