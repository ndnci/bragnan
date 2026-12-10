# Brand assets

| File | Use |
| --- | --- |
| `logo.png` | The Bragnan logo on transparency, with room around it (1254 px). |
| `logo-trim.png` | The same logo trimmed to its glow (846 × 773 px). The source of every app icon. |
| `cover.jpg` | Logo, name and tagline on the dark background, for READMEs, release notes and link previews. |
| `wordmark-light.png`, `wordmark-dark.png` | Logo, name and tagline on transparency, for light and dark pages (the README header). Made from `cover.jpg` and `logo-trim.png`. |

`node scripts/brand-assets.mjs` makes the sized files the apps use from `logo-trim.png`:

- **Web.** The favicon and the Apple touch icon (`apps/web/src/app/icon.png`, `apple-icon.png`),
  the header mark (`apps/web/public/logo.png`), and the PWA and notification icons
  (`apps/web/public/icons/`).
- **Phone app.** The store icon, the Android adaptive icon foreground, the splash image and the
  white notification silhouette (`apps/mobile/assets/`).
- **Browser extension.** Toolbar and store icons (`apps/extension/public/icon/`).
- **Documentation.** The site's logo and favicon (`docs/public/`) and the two wordmarks above.

Run it again after changing the logo, and commit what it writes.

Opaque icons use the cover's background: dark navy `#05021a` with violet corners.

The name and logo are covered by the [trademark policy](../../../TRADEMARKS.md).
