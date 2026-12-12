// @ts-check
import { PNG } from "pngjs";
import QRCode from "qrcode";
import { describe, expect, it } from "vitest";
import { decodeQr, isKeyCode } from "../src/qr.mjs";

const KEY = "otpauth://totp/Example:ada@example.org?secret=JBSWY3DPEHPK3PXP&issuer=Example";

/**
 * A white page of `width` × `height` with the QR code of `text` drawn at (`left`, `top`).
 * @param {string} text @param {number} width @param {number} height @param {number} left @param {number} top
 */
async function page(text, width, height, left, top) {
  const code = PNG.sync.read(await QRCode.toBuffer(text, { type: "png", margin: 2, scale: 4 }));
  const out = new PNG({ width, height });
  out.data.fill(255);
  PNG.bitblt(code, out, 0, 0, code.width, code.height, left, top);
  return { png: PNG.sync.write(out), side: code.width };
}

describe("QR codes", () => {
  it("reads a two-step key shown as a QR code, with the box it covers", async () => {
    const { png, side } = await page(KEY, 600, 400, 250, 120);
    const code = decodeQr(png);
    expect(code?.text).toBe(KEY);
    const box = /** @type {NonNullable<typeof code>} */ (code).box;
    // The whole code is inside the box, and the box stays inside the picture.
    expect(box.x).toBeLessThanOrEqual(250);
    expect(box.y).toBeLessThanOrEqual(120);
    expect(box.x + box.width).toBeGreaterThanOrEqual(250 + side - 8);
    expect(box.y + box.height).toBeGreaterThanOrEqual(120 + side - 8);
    expect(box.x + box.width).toBeLessThanOrEqual(600);
    expect(box.y + box.height).toBeLessThanOrEqual(400);
  });

  it("finds nothing in a picture without a code, or in what is not a PNG", async () => {
    const blank = new PNG({ width: 200, height: 200 });
    blank.data.fill(255);
    expect(decodeQr(PNG.sync.write(blank))).toBeNull();
    expect(decodeQr(Buffer.from("not a picture"))).toBeNull();
  });

  it("tells two-step keys from other codes", async () => {
    expect(isKeyCode(KEY)).toBe(true);
    expect(isKeyCode(` ${KEY}\n`)).toBe(true);
    for (const other of [
      "https://example.org/otpauth://totp/x?secret=ABC",
      "otpauth://totp/Example:ada@example.org?issuer=Example",
      "otpauth://totp/x?secret=",
      "WIFI:S:home;T:WPA;P:secret;;",
    ]) {
      expect(isKeyCode(other), other).toBe(false);
    }
    const { png } = await page("https://example.org/menu", 300, 300, 20, 20);
    const code = decodeQr(png);
    expect(code?.text).toBe("https://example.org/menu");
    expect(isKeyCode(/** @type {NonNullable<typeof code>} */ (code).text)).toBe(false);
  });
});

describe("large pictures", () => {
  it("refuses a picture too large to look at, rather than letting a code through", () => {
    const tall = new PNG({ width: 1280, height: 9000 });
    tall.data.fill(255);
    expect(() => decodeQr(PNG.sync.write(tall))).toThrow(/too long/);
  });
});
