// Pieces of a PDF. cspell:ignore nendobj nstartxref
/**
 * Photos of the pages of a paper document, put together as one PDF. A photo is already a JPEG, which a PDF
 * holds as it is: nothing is drawn again, and nothing leaves the device to make it.
 */

/** The width of a page, in points: A4. Its height follows the photo. */
const WIDTH = 595;

interface Photo {
  width: number;
  height: number;
  /** 1 for grey, 3 for colours, 4 for inks. */
  colours: number;
  /** How far a page is turned to be read, in degrees: a phone writes a photo as its sensor saw it. */
  turn: 0 | 90 | 180 | 270;
}

/** What a JPEG says of itself; null when it is not one. */
export function photoOf(jpeg: Uint8Array): Photo | null {
  if (jpeg[0] !== 0xff || jpeg[1] !== 0xd8) return null;
  const view = new DataView(jpeg.buffer, jpeg.byteOffset, jpeg.byteLength);
  let turn: Photo["turn"] = 0;
  let at = 2;
  while (at + 4 <= jpeg.length) {
    if (jpeg[at] !== 0xff) return null;
    const mark = jpeg[at + 1] ?? 0;
    // Bytes that only fill.
    if (mark === 0xff) {
      at += 1;
      continue;
    }
    const size = view.getUint16(at + 2);
    if (mark === 0xe1) turn = turned(view, at + 4, size - 2) ?? turn;
    // The start of a frame, of any kind; the three others in that range are tables.
    if (mark >= 0xc0 && mark <= 0xcf && mark !== 0xc4 && mark !== 0xc8 && mark !== 0xcc) {
      if (at + 10 > jpeg.length) return null;
      const photo = {
        height: view.getUint16(at + 5),
        width: view.getUint16(at + 7),
        colours: view.getUint8(at + 9),
        turn,
      };
      return photo.width > 0 && photo.height > 0 ? photo : null;
    }
    at += 2 + size;
  }
  return null;
}

/** The turn written in the EXIF part of a photo. */
function turned(view: DataView, at: number, size: number): Photo["turn"] | null {
  const end = Math.min(at + size, view.byteLength);
  // "Exif", two zeros, then a TIFF header.
  if (at + 14 > end || view.getUint32(at) !== 0x45786966) return null;
  const tiff = at + 6;
  const little = view.getUint16(tiff) === 0x4949;
  const table = tiff + view.getUint32(tiff + 4, little);
  if (table + 2 > end) return null;
  const count = view.getUint16(table, little);
  for (let i = 0; i < count; i++) {
    const entry = table + 2 + i * 12;
    if (entry + 12 > end) return null;
    if (view.getUint16(entry, little) !== 0x0112) continue;
    const way = view.getUint16(entry + 8, little);
    return way === 3 ? 180 : way === 6 ? 90 : way === 8 ? 270 : 0;
  }
  return null;
}

/** One PDF with a page per photo, in order. Throws when a photo is not a JPEG. */
export function scanPdf(photos: readonly Uint8Array[]): Uint8Array {
  const text = (s: string) => Uint8Array.from(s, (c) => c.charCodeAt(0));
  const parts: Uint8Array[] = [];
  const places: number[] = [];
  let length = 0;
  const put = (part: Uint8Array | string) => {
    const bytes = typeof part === "string" ? text(part) : part;
    parts.push(bytes);
    length += bytes.length;
  };
  const object = (...content: (Uint8Array | string)[]) => {
    places.push(length);
    put(`${places.length} 0 obj\n`);
    content.forEach(put);
    put("\nendobj\n");
  };
  put("%PDF-1.4\n");
  // Three objects per page, after the catalog and the list of pages.
  const kids = photos.map((_, i) => `${3 + i * 3} 0 R`).join(" ");
  object("<< /Type /Catalog /Pages 2 0 R >>");
  object(`<< /Type /Pages /Count ${photos.length} /Kids [${kids}] >>`);
  photos.forEach((jpeg, i) => {
    const photo = photoOf(jpeg);
    if (!photo) throw new Error("not a JPEG picture");
    const own = 3 + i * 3;
    const upright = photo.turn % 180 === 0;
    const scale = WIDTH / (upright ? photo.width : photo.height);
    const width = Math.round(photo.width * scale);
    const height = Math.round(photo.height * scale);
    const colours = { 1: "/DeviceGray", 4: "/DeviceCMYK" }[photo.colours] ?? "/DeviceRGB";
    const drawn = `q ${width} 0 0 ${height} 0 0 cm /P Do Q`;
    object(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${width} ${height}] /Rotate ${photo.turn} ` +
        `/Contents ${own + 1} 0 R /Resources << /XObject << /P ${own + 2} 0 R >> >> >>`,
    );
    object(`<< /Length ${drawn.length} >>\nstream\n${drawn}\nendstream`);
    object(
      `<< /Type /XObject /Subtype /Image /Width ${photo.width} /Height ${photo.height} /ColorSpace ${colours} ` +
        `/BitsPerComponent 8 /Filter /DCTDecode /Length ${jpeg.length} >>\nstream\n`,
      jpeg,
      "\nendstream",
    );
  });
  const table = length;
  put(`xref\n0 ${places.length + 1}\n0000000000 65535 f \n`);
  for (const place of places) put(`${String(place).padStart(10, "0")} 00000 n \n`);
  put(`trailer\n<< /Size ${places.length + 1} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`);
  const pdf = new Uint8Array(length);
  let at = 0;
  for (const part of parts) {
    pdf.set(part, at);
    at += part.length;
  }
  return pdf;
}
