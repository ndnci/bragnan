/** The look of a page on paper: its own few rules, since the app's are made for a screen. */
const PAPER = `
@page { margin: 18mm 16mm; }
* { box-sizing: border-box; }
body { margin: 0; color: #1d1b2a; font: 11pt/1.55 Inter, ui-sans-serif, "Segoe UI", Roboto, "Noto Sans", sans-serif;
  print-color-adjust: exact; -webkit-print-color-adjust: exact; }
h1 { margin: 0 0 14pt; font-size: 20pt; line-height: 1.2; }
h3, h4, h5, h6 { margin: 14pt 0 6pt; break-after: avoid; }
p, ul, ol { margin: 0 0 8pt; }
table { width: 100%; margin: 8pt 0 12pt; border-collapse: collapse; font-variant-numeric: tabular-nums; }
th, td { padding: 6pt 8pt; border-bottom: 0.5pt solid #c9c6d8; text-align: start; vertical-align: top; }
thead th { border-bottom: 1pt solid #1d1b2a; }
tr, img { break-inside: avoid; }
img, svg { max-width: 100%; }
a { color: inherit; }
hr { border: 0; border-top: 0.5pt solid #c9c6d8; }
button { display: none; }
`;

/**
 * Prints one part of the page, or saves it as a PDF: the browser offers both, in every language and
 * with its fonts. What is printed is a copy, as it is now, alone in a frame of its own.
 */
export function printed(part: HTMLElement, title: string): void {
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  frame.tabIndex = -1;
  frame.style.cssText =
    "position:fixed;inset-inline-end:0;bottom:0;width:0;height:0;border:0;visibility:hidden";
  document.body.append(frame);
  const [page, view] = [frame.contentDocument, frame.contentWindow];
  if (!page || !view) return frame.remove();
  page.documentElement.lang = document.documentElement.lang;
  page.documentElement.dir = document.documentElement.dir;
  // The name the browser gives to the file: that of the page around in some, of the frame in others.
  const was = document.title;
  page.title = title;
  document.title = title;
  const style = page.createElement("style");
  style.textContent = PAPER;
  page.head.append(style);
  page.body.append(...[...part.childNodes].map((node) => page.importNode(node, true)));
  const done = () => {
    document.title = was;
    // Removed at once, some browsers would print nothing.
    setTimeout(() => frame.remove(), 1000);
  };
  view.addEventListener("afterprint", done, { once: true });
  view.focus();
  view.print();
}
