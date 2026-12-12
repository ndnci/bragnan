// @ts-check
// QR codes in pictures of a page (ADR-0042): a sign-up page often shows its two-step key only as a
// QR code holding an `otpauth://` address. The driver reads it for the server, and covers it in
// the screenshots the model sees.

import jsQRModule from "jsqr";
import { PNG } from "pngjs";
import { refusal } from "./rules.mjs";

// jsQR is a CommonJS module: under Node its default import is the function itself, while its
// types describe an ES module with a default export.
const jsQR = /** @type {typeof jsQRModule.default} */ (/** @type {unknown} */ (jsQRModule));

/** Largest picture decoded, in pixels: a full-page capture of a longer page is refused. */
const MAX_PIXELS = 1280 * 8000;

/** @typedef {{ x: number, y: number, width: number, height: number }} Box */

/**
 * The QR code in a PNG picture, with the box it covers in the picture's pixels, or null. One code
 * per call: cover it and look again to find the next. Throws for a picture too large to look at.
 * @param {Buffer} png
 * @returns {{ text: string, box: Box } | null}
 */
export function decodeQr(png) {
  let image;
  try {
    image = PNG.sync.read(png);
  } catch {
    return null;
  }
  if (image.width === 0 || image.height === 0) return null;
  // Not looked at means not covered: refused rather than shown.
  if (image.width * image.height > MAX_PIXELS) {
    throw refusal("The page is too long to check whole: capture the visible part.", "too_large");
  }
  const pixels = new Uint8ClampedArray(image.data.buffer, image.data.byteOffset, image.data.length);
  const found = jsQR(pixels, image.width, image.height, { inversionAttempts: "attemptBoth" });
  if (!found) return null;
  const l = found.location;
  const corners = [l.topLeftCorner, l.topRightCorner, l.bottomLeftCorner, l.bottomRightCorner];
  const xs = corners.map((c) => c.x);
  const ys = corners.map((c) => c.y);
  // The quiet zone around the code, and some more: what is covered must not be readable.
  const side = Math.max(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  const margin = Math.ceil(side * 0.15) + 4;
  const x = Math.max(0, Math.floor(Math.min(...xs)) - margin);
  const y = Math.max(0, Math.floor(Math.min(...ys)) - margin);
  return {
    text: found.data,
    box: {
      x,
      y,
      width: Math.min(image.width, Math.ceil(Math.max(...xs)) + margin) - x,
      height: Math.min(image.height, Math.ceil(Math.max(...ys)) + margin) - y,
    },
  };
}

/**
 * Whether a QR code's text is a two-step key: an `otpauth://` address with a secret.
 * @param {string} text
 */
export function isKeyCode(text) {
  const t = text.trim();
  if (!/^otpauth:\/\//i.test(t)) return false;
  try {
    return (new URL(t).searchParams.get("secret") ?? "").length > 0;
  } catch {
    return false;
  }
}
