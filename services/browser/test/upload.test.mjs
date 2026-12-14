// @ts-check
import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { MAX_UPLOAD, UploadParts, checkUpload } from "../src/rules.mjs";

const sha = (/** @type {Buffer} */ b) => createHash("sha256").update(b).digest("hex");

describe("uploads (ADR-0052)", () => {
  it("joins the parts of a file in order and checks its size and digest", () => {
    const file = Buffer.from("%PDF-1.4 a curriculum vitae");
    const parts = new UploadParts();
    parts.add(0, file.subarray(0, 10).toString("base64"));
    parts.add(1, file.subarray(10).toString("base64"));
    const got = parts.take({ size: file.length, sha256: sha(file) });
    expect(got.equals(file)).toBe(true);
    // Taken once: nothing is left for a second upload.
    expect(() => parts.take({ size: file.length, sha256: sha(file) })).toThrow(/No file/);
  });

  it("refuses parts out of order, a wrong size or digest, and files over the cap", () => {
    const parts = new UploadParts();
    expect(() => parts.add(1, "AAAA")).toThrow(/order/);
    parts.add(0, Buffer.from("abc").toString("base64"));
    expect(() => parts.take({ size: 4, sha256: sha(Buffer.from("abc")) })).toThrow(/size/);
    parts.add(0, Buffer.from("abc").toString("base64"));
    expect(() => parts.take({ size: 3, sha256: "0".repeat(64) })).toThrow(/digest/);
    // A new first part starts over.
    parts.add(0, Buffer.from("xyz").toString("base64"));
    expect(parts.take({ size: 3, sha256: sha(Buffer.from("xyz")) }).toString()).toBe("xyz");
    const big = new UploadParts();
    const chunk = Buffer.alloc(2 * 1024 * 1024).toString("base64");
    for (let i = 0; i < MAX_UPLOAD / (2 * 1024 * 1024); i += 1) big.add(i, chunk);
    expect(() => big.add(5, Buffer.from("x").toString("base64"))).toThrow(/10 MB/);
    expect(() => big.add(0, "not base64!")).toThrow(/base64/);
  });

  it("checks what an upload names: a plain file name, a media type, a site and a target", () => {
    const ok = checkUpload({
      name: "../CV Ada.pdf",
      mime: "application/pdf",
      size: 12,
      sha256: "a".repeat(64),
      host: "jobs.example",
    });
    expect(ok).toMatchObject({ name: "CV Ada.pdf", mime: "application/pdf", size: 12, host: "jobs.example" });
    expect(ok.target).toBeNull();
    const target = checkUpload({
      name: "cv.pdf",
      mime: "not a type",
      size: 1,
      sha256: "b".repeat(64),
      host: "jobs.example",
      target: { role: "button", name: "Upload your CV" },
    });
    expect(target.mime).toBe("application/octet-stream");
    expect(target.target).toMatchObject({ role: "button", name: "Upload your CV" });
    for (const bad of [
      { name: "cv.pdf", mime: "application/pdf", size: 0, sha256: "a".repeat(64), host: "jobs.example" },
      {
        name: "cv.pdf",
        mime: "application/pdf",
        size: MAX_UPLOAD + 1,
        sha256: "a".repeat(64),
        host: "x.example",
      },
      { name: "cv.pdf", mime: "application/pdf", size: 1, sha256: "nope", host: "jobs.example" },
      { name: "cv.pdf", mime: "application/pdf", size: 1, sha256: "a".repeat(64) },
      {
        name: "cv.pdf",
        mime: "application/pdf",
        size: 1,
        sha256: "a".repeat(64),
        host: "x.example",
        target: { role: "Button!" },
      },
    ]) {
      expect(() => checkUpload(bad), JSON.stringify(bad)).toThrow();
    }
  });
});
