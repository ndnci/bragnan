#!/usr/bin/env node
// Makes every logo file the apps use from the brand sources in docs/assets/brand:
// web favicon, PWA and notification icons, the header mark, and the phone app's icons.
// Run after changing a source: `node scripts/brand-assets.mjs` (sharp comes with the web app).
import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const fromWeb = createRequire(join(root, "apps/web/package.json"));
const sharp = createRequire(fromWeb.resolve("next/package.json"))("sharp");

const SOURCE = join(root, "docs/assets/brand/logo-trim.png");
// Room around the trimmed mark for its glow, as a share of its longest side.
const MARGIN = 0.05;
// Dark navy with violet corners, as on the cover.
const BACKGROUND = (size) =>
  Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}">
  <defs>
    <radialGradient id="a" cx="0" cy="0" r="0.9"><stop offset="0" stop-color="#2a0376"/><stop offset="1" stop-color="#2a0376" stop-opacity="0"/></radialGradient>
    <radialGradient id="b" cx="1" cy="1" r="0.9"><stop offset="0" stop-color="#28036e"/><stop offset="1" stop-color="#28036e" stop-opacity="0"/></radialGradient>
  </defs>
  <rect width="100%" height="100%" fill="#05021a"/>
  <rect width="100%" height="100%" fill="url(#a)" opacity="0.7"/>
  <rect width="100%" height="100%" fill="url(#b)" opacity="0.7"/>
</svg>`);

/** The trimmed mark centred on a transparent square, with a little room for the glow. */
async function square() {
  const { width, height } = await sharp(SOURCE).metadata();
  const side = Math.round(Math.max(width, height) * (1 + 2 * MARGIN));
  const x = Math.floor((side - width) / 2);
  const y = Math.floor((side - height) / 2);
  return sharp(SOURCE)
    .extend({ left: x, right: side - width - x, top: y, bottom: side - height - y, background: "#0000" })
    .png()
    .toBuffer();
}
const SQUARE = await square();
const mark = () => sharp(SQUARE);

function out(path) {
  const file = join(root, path);
  mkdirSync(dirname(file), { recursive: true });
  return file;
}

const png = (s) => s.png({ compressionLevel: 9, palette: true, quality: 95, effort: 10 });

/** The mark alone, on transparency. */
async function transparent(path, size, scale = 1) {
  const inner = Math.round(size * scale);
  const pad = Math.floor((size - inner) / 2);
  const img = mark()
    .resize(inner, inner)
    .extend({
      top: pad,
      bottom: size - inner - pad,
      left: pad,
      right: size - inner - pad,
      background: "#0000",
    });
  await png(img).toFile(out(path));
}

/** The mark on the brand background (icons that must be opaque). */
async function opaque(path, size, scale) {
  const inner = Math.round(size * scale);
  const logo = await mark().resize(inner, inner).png().toBuffer();
  const img = sharp(BACKGROUND(size)).composite([{ input: logo, gravity: "center" }]);
  await png(img).toFile(out(path));
}

/** A white silhouette for system notification icons (Android shows only the alpha). */
async function silhouette(path, size) {
  // The bright parts (orbits, rim) carry the shape; the dark sphere would fill it in.
  const alpha = await mark()
    .resize(size, size)
    .flatten({ background: "#000" })
    .greyscale()
    .linear(1.8, -20)
    .toBuffer();
  const img = sharp({ create: { width: size, height: size, channels: 3, background: "#fff" } }).joinChannel(
    alpha,
  );
  await img.png({ compressionLevel: 9 }).toFile(out(path));
}

await transparent("apps/web/src/app/icon.png", 256);
await opaque("apps/web/src/app/apple-icon.png", 180, 0.86);
await transparent("apps/web/public/logo.png", 128);
await transparent("docs/public/logo.png", 256);
await transparent("docs/public/favicon.png", 64);
await transparent("apps/web/public/icons/icon-192.png", 192);
await transparent("apps/web/public/icons/icon-512.png", 512);
await opaque("apps/web/public/icons/maskable-512.png", 512, 0.7);
await silhouette("apps/web/public/icons/badge-96.png", 96);

await opaque("apps/mobile/assets/icon.png", 1024, 0.86);
await transparent("apps/mobile/assets/adaptive-icon.png", 1024, 0.66);
await transparent("apps/mobile/assets/splash-icon.png", 512);
await silhouette("apps/mobile/assets/notification-icon.png", 96);

// Browser extension: toolbar and store icons (WXT picks up public/icon/<size>.png).
for (const size of [16, 32, 48, 96, 128]) await transparent(`apps/extension/public/icon/${size}.png`, size);

// Desktop app: its page, and the picture `tauri icon` makes the icons of each system from.
await transparent("apps/desktop/public/logo.png", 128);
await transparent("apps/desktop/app-icon.png", 1024, 0.92);

// Deployment platform catalogues (Coolify, Dokploy, OpenShip).
await opaque("deploy/platforms/coolify/bragnan.png", 512, 0.86);
await opaque("deploy/platforms/dokploy/bragnan/bragnan.png", 512, 0.86);
await opaque("deploy/platforms/openship/bragnan.png", 512, 0.86);

// README and documentation header: the mark and the name with its tagline, for light and dark
// pages. The lettering is lifted from the cover (its brightness becomes the opacity), so it keeps
// the cover's typeface.
async function wordmark(path, rgb) {
  const COVER = join(root, "docs/assets/brand/cover.jpg");
  const box = { left: 530, top: 430, width: 785, height: 230 };
  const { data, info } = await sharp(COVER)
    .extract(box)
    .greyscale()
    .raw()
    .toBuffer({ resolveWithObject: true });
  const text = Buffer.alloc(info.width * info.height * 4);
  for (let i = 0; i < info.width * info.height; i++) {
    const alpha = Math.max(0, Math.min(1, (data[i] - 45) / (235 - 45)));
    text[i * 4] = rgb[0];
    text[i * 4 + 1] = rgb[1];
    text[i * 4 + 2] = rgb[2];
    text[i * 4 + 3] = Math.round(alpha * 255);
  }
  const height = info.height;
  const logo = await sharp(SOURCE).resize({ height }).png().toBuffer();
  const logoWidth = (await sharp(logo).metadata()).width;
  const gap = 40;
  const width = logoWidth + gap + info.width;
  const lettering = await sharp(text, { raw: { width: info.width, height, channels: 4 } })
    .png()
    .toBuffer();
  await png(
    sharp({ create: { width, height, channels: 4, background: "#0000" } }).composite([
      { input: logo, left: 0, top: 0 },
      { input: lettering, left: logoWidth + gap, top: 0 },
    ]),
  ).toFile(out(path));
}
await wordmark("docs/assets/brand/wordmark-light.png", [17, 11, 61]);
await wordmark("docs/assets/brand/wordmark-dark.png", [255, 255, 255]);

console.log("brand assets written");
