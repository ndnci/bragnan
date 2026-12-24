// Puts an answer on the clipboard: its text with its form, or a picture of it.

export interface Copied {
  markdown: string;
  html: string;
}

/** The most pixels every browser can draw at once: phones give up above. */
const PIXELS = 16_000_000;
/** The longest side a canvas can have. */
const SIDE = 16_000;
/** Around the picture, in CSS pixels. */
const MARGIN = 28;

/** How much a picture of this size can be enlarged, twice at most, to be sharp and still be drawn. */
export function pictureScale(width: number, height: number): number {
  const [w, h] = [width + 2 * MARGIN, height + 2 * MARGIN];
  return Math.min(2, SIDE / Math.max(w, h), Math.sqrt(PIXELS / (w * h)));
}

/** The answer as it was written, when the instance cannot give its form: it is still on screen. */
export function asWritten(markdown: string): Copied {
  const safe = markdown.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
  const paragraphs = safe.split(/\n{2,}/).map((p) => `<p>${p.replaceAll("\n", "<br>")}</p>`);
  return { markdown, html: paragraphs.join("") };
}

/** Without a secure address (an instance at http://…), a browser has only its old way to copy. */
function copyTheOldWay({ markdown, html }: Copied): boolean {
  const onCopy = (e: ClipboardEvent) => {
    e.clipboardData?.setData("text/plain", markdown);
    e.clipboardData?.setData("text/html", html);
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  document.addEventListener("copy", onCopy, true);
  try {
    return document.execCommand("copy");
  } finally {
    document.removeEventListener("copy", onCopy, true);
  }
}

/** Copies the text with its form. It is given as it arrives: a browser only listens right after the click. */
export async function copyText(answer: Promise<Copied>): Promise<void> {
  if (typeof ClipboardItem !== "undefined" && navigator.clipboard?.write) {
    const as = (type: "text/plain" | "text/html", of: keyof Copied) =>
      answer.then((a) => new Blob([a[of]], { type }));
    await navigator.clipboard.write([
      new ClipboardItem({ "text/plain": as("text/plain", "markdown"), "text/html": as("text/html", "html") }),
    ]);
  } else if (!copyTheOldWay(await answer)) throw new Error("the browser refused to copy");
}

/** Draws what `node` shows, whole, on the colour of its card. */
export async function pictureOf(node: HTMLElement): Promise<Blob> {
  const { domToCanvas } = await import("modern-screenshot");
  const { width, height } = node.getBoundingClientRect();
  const scale = pictureScale(width, height);
  const color = getComputedStyle(document.documentElement).getPropertyValue("--surface").trim() || "#fff";
  const drawn = await domToCanvas(node, {
    scale,
    backgroundColor: color,
    // Buttons that only act on the page say nothing in a picture.
    filter: (n) => !(n instanceof Element && n.matches("[data-no-picture], .markdown-code-head button")),
  });
  const margin = Math.round(MARGIN * scale);
  const page = document.createElement("canvas");
  page.width = drawn.width + 2 * margin;
  page.height = drawn.height + 2 * margin;
  const ink = page.getContext("2d");
  if (!ink) throw new Error("no canvas");
  ink.fillStyle = color;
  ink.fillRect(0, 0, page.width, page.height);
  ink.drawImage(drawn, margin, margin);
  return new Promise((done, fail) =>
    page.toBlob((blob) => (blob ? done(blob) : fail(new Error("no picture"))), "image/png"),
  );
}

export function savePicture(blob: Blob, name: string): void {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = `${
    name
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 60) || "bragnan"
  }.png`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
}

/** Copies the picture, or saves it where the browser does not copy pictures. Says which. */
export async function copyPicture(picture: Promise<Blob>, name: string): Promise<"copied" | "saved"> {
  const able =
    typeof ClipboardItem !== "undefined" &&
    !!navigator.clipboard?.write &&
    ClipboardItem.supports?.("image/png") !== false;
  if (able) {
    try {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": picture })]);
      return "copied";
    } catch {
      // It took too long after the click, or the browser said no: the file is there all the same.
    }
  }
  savePicture(await picture, name);
  return "saved";
}
