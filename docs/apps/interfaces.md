# App interfaces

An app may ship an HTML page (`ui.entry` in the manifest). Bragnan shows it in a frame on the
app's page, under a strict sandbox:

- an opaque origin: no cookies, no storage shared with Bragnan, no access to its pages;
- no network at all (`connect-src 'none'`): fetch data through the app's own tools;
- scripts, styles, images and fonts only from the package (inline is allowed);
- no form submission (the browser does not even fire `submit`: handle clicks and the Enter key
  yourself), no top-level navigation, no pop-ups.

Files under the entry page's folder are served from the package (except `.sql`).

## The bridge

Copy [`sdk/js/bragnan-app.js`](../../sdk/js/bragnan-app.js) next to your page (types in
`bragnan-app.d.ts`):

```html
<script src="bragnan-app.js"></script>
<script>
  bragnan.ready().then(async (ctx) => {
    // ctx: { appId, locale, theme }; <html> already has lang and data-theme set
    const out = await bragnan.call("habit_summary", {});
    render(JSON.parse(out.content));
    bragnan.resize();
  });
</script>
```

| Function                | What it does                                                                     |
| ----------------------- | -------------------------------------------------------------------------------- |
| `bragnan.ready()`       | Resolves with the context once the host has answered. Call it first.            |
| `bragnan.call(tool, args)` | Calls one of this app's own tools (the short name, not `app_…`). Resolves with `{ content, summary }`. |
| `bragnan.resize()`      | Fits the frame to the page height.                                               |

A page can only call its own app's tools, with the person's permissions and policies. Tools with
an `external` effect, or a `sensitive` or `critical` risk, ask the person to confirm in Bragnan
before running; refusing rejects the promise. Calls are rate limited.

## Messages

For pages that do not use `bragnan-app.js`, messages go through `window.parent.postMessage` and
always carry `bragnan: 1`:

| From page                                     | Answer from Bragnan                                             |
| --------------------------------------------- | --------------------------------------------------------------- |
| `{ type: "ready" }`                           | `{ type: "context", app_id, locale, theme }`                    |
| `{ type: "call", id, tool, args }`            | `{ id, ok: { content, summary } }` or `{ id, error: "message" }` |
| `{ type: "resize", height }`                  | none                                                            |
