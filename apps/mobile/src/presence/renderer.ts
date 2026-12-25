/** What three.js draws with on a view of this phone, which is not the page's canvas it expects. */
import type { ExpoWebGLRenderingContext } from "expo-gl";
import { WebGLRenderer } from "three";

export function rendererOn(gl: ExpoWebGLRenderingContext): WebGLRenderer {
  const { drawingBufferWidth: width, drawingBufferHeight: height } = gl;
  // three.js sets options of the page's images that this context does not have, and says nothing of ours.
  const store = gl.pixelStorei.bind(gl);
  gl.pixelStorei = (name, value) => {
    if (name === gl.UNPACK_FLIP_Y_WEBGL) store(name, value);
  };
  const canvas = {
    width,
    height,
    clientWidth: width,
    clientHeight: height,
    style: {},
    addEventListener() {},
    removeEventListener() {},
    getContext: () => gl,
  };
  const renderer = new WebGLRenderer({
    canvas: canvas as unknown as HTMLCanvasElement,
    context: gl,
    alpha: true,
    antialias: true,
  });
  renderer.setSize(width, height, false);
  renderer.setClearColor(0, 0);
  return renderer;
}
