import { describe, expect, it } from "vitest";
import { pictureChange, pictureOf, READY, readyPath } from "./pagePicture";

const looks = { fit: "whole", blurred: true, veil: "light" };
const page = { picture: { id: "p1", gone: false, ...looks } };

describe("the picture behind a page", () => {
  it("asks for nothing when nothing changed", () => {
    expect(pictureChange(page, pictureOf(page))).toBeUndefined();
    expect(pictureChange({}, pictureOf({}))).toBeUndefined();
    expect(pictureChange(undefined, pictureOf())).toBeUndefined();
  });

  it("says a new file with how it is shown, or only how the one there is shown", () => {
    expect(pictureChange(page, { ...pictureOf(page), file: "f1" })).toEqual({ file_id: "f1", ...looks });
    expect(pictureChange(page, { ...pictureOf(page), veil: "strong" })).toEqual({ ...looks, veil: "strong" });
  });

  it("says one that is ready, once, instead of a file", () => {
    const [first, second] = READY;
    const has = { picture: { ...page.picture, ready: first! } };
    expect(pictureChange({}, { ...pictureOf({}), ready: first! })).toMatchObject({ ready: first });
    expect(pictureChange(has, { ...pictureOf(has), ready: second! })).toEqual({ ready: second, ...looks });
    // Taken off, then chosen again: it is the one that is there.
    expect(pictureChange(has, { ...pictureOf(has), kept: false })).toBeUndefined();
    expect(pictureChange(has, { ...pictureOf(has), kept: false, ready: null })).toBeNull();
    expect(readyPath(first!, true)).toBe(`/backgrounds/${first}-small.webp`);
  });

  it("takes it off, and leaves one whose file is gone as it is", () => {
    expect(pictureChange(page, { ...pictureOf(page), kept: false })).toBeNull();
    const gone = { picture: { ...page.picture, gone: true } };
    expect(pictureOf(gone).kept).toBe(false);
    expect(pictureChange(gone, pictureOf(gone))).toBeUndefined();
  });
});
