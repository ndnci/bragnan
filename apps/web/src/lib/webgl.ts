import { useSyncExternalStore } from "react";

let webgl2: boolean | undefined;
function supportsWebGL2(): boolean {
  if (webgl2 === undefined) {
    try {
      webgl2 = Boolean(document.createElement("canvas").getContext("webgl2"));
    } catch {
      webgl2 = false;
    }
  }
  return webgl2;
}
const noopSubscribe = () => () => {};

/** Whether a 3D scene can be drawn by the graphics card; null until the browser was asked. */
export function useWebGL(): boolean | null {
  return useSyncExternalStore<boolean | null>(noopSubscribe, supportsWebGL2, () => null);
}
