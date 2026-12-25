import { describe, expect, it } from "vitest";
import { photoOf, scanPdf } from "./scan";

/** The parts of a JPEG that say what it is, without its picture. */
function jpeg(width: number, height: number, way?: number): Uint8Array {
  const exif = way
    ? [0xff, 0xe1, 0, 34, ...[..."Exif"].map((c) => c.charCodeAt(0)), 0, 0]
        // Big end first, one entry: the orientation.
        .concat([0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, way, 0, 0, 0, 0, 0, 0])
    : [];
  const frame = [0xff, 0xc0, 0, 11, 8, height >> 8, height & 255, width >> 8, width & 255, 3, 0, 0, 0];
  return Uint8Array.from([0xff, 0xd8, ...exif, ...frame, 0xff, 0xd9]);
}

const words = (bytes: Uint8Array) => Array.from(bytes, (b) => String.fromCharCode(b)).join("");

describe("a paper document photographed page by page", () => {
  it("knows the size of a photo, and how it is turned", () => {
    expect(photoOf(jpeg(3000, 4000))).toEqual({ width: 3000, height: 4000, colours: 3, turn: 0 });
    expect(photoOf(jpeg(4000, 3000, 6))?.turn).toBe(90);
    expect(photoOf(jpeg(4000, 3000, 8))?.turn).toBe(270);
    expect(photoOf(Uint8Array.from([0x89, 0x50, 0x4e, 0x47]))).toBeNull();
    expect(photoOf(new Uint8Array())).toBeNull();
  });

  it("makes one PDF, each photo on its page and where the table says", () => {
    const pdf = words(scanPdf([jpeg(3000, 4000), jpeg(4000, 3000, 6)]));
    expect(pdf.startsWith("%PDF-1.4")).toBe(true);
    expect(pdf).toContain("/Count 2 /Kids [3 0 R 6 0 R]");
    expect(pdf).toContain("/MediaBox [0 0 595 793] /Rotate 0");
    // Turned a quarter, it is read upright: its short side is the width of the page.
    expect(pdf).toContain("/MediaBox [0 0 793 595] /Rotate 90");
    const table = Number(/startxref\n(\d+)/.exec(pdf)?.[1]);
    expect(pdf.slice(table, table + 4)).toBe("xref");
    const places = [...pdf.slice(table).matchAll(/(\d{10}) 00000 n/g)].map((m) => Number(m[1]));
    expect(places).toHaveLength(8);
    places.forEach((place, i) => expect(pdf.slice(place, place + 8)).toBe(`${i + 1} 0 obj\n`));
  });

  it("refuses what is not a photo", () => {
    expect(() => scanPdf([Uint8Array.from([1, 2, 3])])).toThrow();
  });
});
