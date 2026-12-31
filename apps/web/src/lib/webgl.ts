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
const listeners = new Set<() => void>();
const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => void listeners.delete(tell);
};

/** The device took the graphics back and does not give them again: what is drawn without them is shown. */
export function withoutWebGL() {
  webgl2 = false;
  for (const tell of listeners) tell();
}

/** Whether a 3D scene can be drawn by the graphics card; null until the browser was asked. */
export function useWebGL(): boolean | null {
  return useSyncExternalStore<boolean | null>(listen, supportsWebGL2, () => null);
}
