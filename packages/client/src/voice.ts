/** What the screens say of the models of the voice service: which one to take, and which ones are for whom (ADR-0287). */

export interface VoiceModel {
  id: string;
  kind: string;
  /** `multi`: nearly every language. */
  languages: string[];
  installed: boolean;
  assessment: { rating: string };
}

/** The models that write speech down, the one to have first, as `EARS` of `crates/agent/src/voice_local.rs`. */
const EARS = ["parakeet-ultra", "whisper-base", "whisper-small", "whisper-tiny"];

/** Whether a model knows a language, named as `fr` or `fr-CA`. */
export function knows(model: Pick<VoiceModel, "languages">, language: string): boolean {
  const code = language.split(/[-_]/)[0]!.toLowerCase();
  return model.languages.includes("multi") || model.languages.includes(code);
}

/** The model to install for who speaks this language: the first this server has the power for, or that works at all. */
export function advisedEar<M extends VoiceModel>(models: readonly M[], language: string): M | null {
  const ears = EARS.flatMap((id) => models.find((m) => m.id === id && m.kind === "stt") ?? []).filter((m) =>
    knows(m, language),
  );
  return (
    ears.find((m) => m.assessment.rating === "suited") ??
    ears.find((m) => m.assessment.rating === "limited") ??
    null
  );
}

/** What is on the server or for this language first; the others are only a click away. */
export function voiceShelf<M extends VoiceModel>(
  models: readonly M[],
  kind: "stt" | "tts",
  language: string,
  /** What goes on now: it does not hide while it is downloaded. */
  under: (m: M) => boolean = () => false,
): { shown: M[]; others: M[]; advised: M | null } {
  const of = models.filter((m) => m.kind === kind);
  const advised = kind === "stt" ? advisedEar(of, language) : null;
  const first = (m: M) =>
    m.installed || under(m) || (kind === "stt" ? m.id === advised?.id : knows(m, language));
  const rank = (m: M) => (m.id === advised?.id ? 0 : m.installed ? 1 : 2);
  return {
    shown: of.filter(first).sort((a, b) => rank(a) - rank(b)),
    others: of.filter((m) => !first(m)),
    advised,
  };
}
