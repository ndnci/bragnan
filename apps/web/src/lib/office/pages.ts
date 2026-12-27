/** The width a document or a slide is drawn at; the frame is then made as wide as its place. */
export const PAGE_WIDTH = 1000;

/** What a page of a file may do in its frame: show itself, with what it holds. */
const POLICY = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:";

function page(body: string, style: string): string {
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${POLICY}"><base target="_blank"><style>html{color-scheme:light}body{margin:0;background:#e9ebf0;font-family:Calibri,Carlito,"Segoe UI",Arial,sans-serif}${style}</style></head><body>${body}</body></html>`;
}

/**
 * A Word file as a page to put in a frame without scripts. It is made apart from the document on the screen:
 * nothing of the file ever becomes an element of the app.
 */
export async function wordPage(file: ArrayBuffer): Promise<string> {
  const { renderAsync } = await import("docx-preview");
  const apart = document.implementation.createHTMLDocument("");
  const holder = apart.createElement("div");
  await renderAsync(file, holder, holder, {
    inWrapper: true,
    breakPages: true,
    ignoreLastRenderedPageBreak: true,
    renderHeaders: true,
    renderFooters: true,
    renderAltChunks: false,
    renderComments: false,
    useBase64URL: true,
  });
  return page(
    holder.innerHTML,
    ".docx-wrapper{background:none!important;padding:24px!important}.docx-wrapper>section.docx{margin-bottom:24px!important;box-shadow:0 1px 6px rgba(20,30,60,.18)!important}",
  );
}

/** The slides of a PowerPoint file, one under the other, as a page to put in a frame without scripts. */
export async function slidesPage(file: ArrayBuffer): Promise<string> {
  const { pptxToHtml } = await import("@jvmr/pptx-to-html");
  const slides = await pptxToHtml(file, { width: 960, height: 540, scaleToFit: true, letterbox: true });
  if (slides.length === 0) throw new Error("no slide");
  return page(
    slides.map((s) => `<section>${s}</section>`).join(""),
    "body{padding:20px 0}section{position:relative;width:960px;margin:0 auto 20px;overflow:hidden;background:#fff;box-shadow:0 1px 6px rgba(20,30,60,.18)}section:last-child{margin-bottom:0}",
  );
}
