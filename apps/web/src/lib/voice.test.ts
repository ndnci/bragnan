// Sample text in other languages, on purpose. cspell:ignore Amélie
import { describe, expect, it } from "vitest";
import { CHUNK_CHARS, chunkText } from "@bragnan/client/speech";
import { level, pickSystemVoice, recorderMime, speechText } from "./voice";

describe("voice", () => {
  it("reads an answer without its Markdown, links or code", async () => {
    const md = [
      "# Your trip",
      "",
      "Here is **the plan** for _tomorrow_, see [the map](https://maps.example/x).",
      "- Leave at `8:00`",
      "- Visit https://example.org/museum",
      "```js",
      "console.log('hidden')",
      "```",
      "> Remember your ticket.",
    ].join("\n");
    const out = await speechText(md, "(code)");
    expect(out).toBe(
      "Your trip\nHere is the plan for tomorrow, see the map.\nLeave at 8:00\nVisit\n(code)\nRemember your ticket.",
    );
    expect(out).not.toMatch(/console|https?:|\*|`|\[/);
  });

  it("cuts text at sentence ends into short pieces", () => {
    const text = "One. Two is longer! Three? Four.";
    expect(chunkText(text, 14)).toEqual(["One.", "Two is longer!", "Three? Four."]);
    expect(chunkText(text)).toEqual([text]);
    const long = Array.from({ length: 200 }, (_, i) => `word${i}`).join(" ");
    const pieces = chunkText(long);
    expect(pieces.length).toBeGreaterThan(1);
    expect(pieces.every((p) => p.length <= CHUNK_CHARS)).toBe(true);
    expect(pieces.join(" ")).toBe(long);
    expect(chunkText("  \n ")).toEqual([]);
  });

  it("records in the first format the browser supports", () => {
    expect(recorderMime((m) => m === "audio/mp4")).toBe("audio/mp4");
    expect(recorderMime(() => true)).toBe("audio/webm;codecs=opus");
    expect(recorderMime(() => false)).toBeNull();
  });

  it("chooses the voice asked for, else a female voice of the language", () => {
    const voices = [
      { name: "Thomas", lang: "fr-FR" },
      { name: "Amélie", lang: "fr-CA" },
      { name: "Samantha", lang: "en-US", default: true },
      { name: "Daniel", lang: "en-GB" },
    ];
    expect(pickSystemVoice(voices, "fr")?.name).toBe("Amélie");
    expect(pickSystemVoice(voices, "fr", "Thomas")?.name).toBe("Thomas");
    expect(pickSystemVoice(voices, "en-GB")?.name).toBe("Samantha");
    expect(pickSystemVoice(voices, "de")).toBeNull();
    expect(pickSystemVoice(voices, "fr", "Unknown")?.name).toBe("Amélie");
  });

  it("measures how loud a frame is", () => {
    expect(level(new Uint8Array(512).fill(128))).toBe(0);
    expect(level(Uint8Array.from({ length: 512 }, (_, i) => (i % 2 ? 228 : 28)))).toBeGreaterThan(0.7);
    expect(level([])).toBe(0);
  });
});
