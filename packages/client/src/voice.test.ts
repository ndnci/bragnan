import { describe, expect, it } from "vitest";
import catalog from "../../../services/voice/catalog.json";
import { advisedEar, knows, voiceShelf, type VoiceModel } from "./voice";

/** The models of the catalog, on a server where each has this rating. */
const models = (rating: (id: string) => string, installed: string[] = []): VoiceModel[] =>
  catalog.models.map((m) => ({
    id: m.id,
    kind: m.kind,
    languages: m.languages,
    installed: installed.includes(m.id),
    assessment: { rating: rating(m.id) },
  }));
const suited = models(() => "suited");

describe("the model that writes speech down", () => {
  it("is the best one this server has the power for", () => {
    expect(advisedEar(suited, "fr")?.id).toBe("parakeet-ultra");
    const small = models((id) => (id === "parakeet-ultra" ? "not_recommended" : "suited"));
    expect(advisedEar(small, "fr")?.id).toBe("whisper-base");
    expect(
      advisedEar(
        models((id) => (id === "whisper-tiny" ? "limited" : "not_recommended")),
        "fr",
      )?.id,
    ).toBe("whisper-tiny");
    expect(
      advisedEar(
        models(() => "not_recommended"),
        "fr",
      ),
    ).toBeNull();
  });

  it("knows the language people speak", () => {
    expect(advisedEar(suited, "ja")?.id).toBe("whisper-base");
    expect(knows({ languages: ["pt"] }, "pt-BR")).toBe(true);
    expect(knows({ languages: ["en", "fr"] }, "ar")).toBe(false);
  });
});

describe("the models on the screen", () => {
  it("shows the advised one and what is there, and folds the others", () => {
    const { shown, others, advised } = voiceShelf(
      models(() => "suited", ["whisper-tiny"]),
      "stt",
      "fr",
    );
    expect(advised?.id).toBe("parakeet-ultra");
    expect(shown.map((m) => m.id)).toEqual(["parakeet-ultra", "whisper-tiny"]);
    expect(others.map((m) => m.id)).toEqual(["whisper-base", "whisper-small"]);
  });

  it("shows the voices of the language, and one that is being downloaded", () => {
    const { shown, others } = voiceShelf(suited, "tts", "fr", (m) => m.id === "piper-de_DE-thorsten-medium");
    expect(shown.map((m) => m.id)).toEqual([
      "piper-fr_FR-siwis-medium",
      "piper-fr_FR-gilles-low",
      "piper-de_DE-thorsten-medium",
    ]);
    expect(others.length + shown.length).toBe(suited.filter((m) => m.kind === "tts").length);
  });
});
