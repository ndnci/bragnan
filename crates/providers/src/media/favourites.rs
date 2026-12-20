//! The model used for each kind of creation when nobody chose one (ADR-0086): a good one of the
//! service at an ordinary price, not its most expensive. Each list is in order: the first one the
//! service has is used, so that a model it retires gives way to the next.

use super::ModelUse;
use crate::ProviderKind;

pub fn favourites(kind: ProviderKind, wanted: ModelUse) -> &'static [&'static str] {
    use ModelUse::{Image, Music, Sound, Speech, Video};
    use ProviderKind as P;
    match (kind, wanted) {
        (P::Openai, Image) => &["gpt-image-2.6-flare", "gpt-image-2.5-flare", "gpt-image-2"],
        (P::Openai, Speech) => &["gpt-4o-mini-tts", "tts-1"],
        (P::Gemini, Image) => &["gemini-nano-banana-3", "gemini-3.1-flash-image"],
        (P::Gemini, Video) => &["gemini-omni-1.2-flash", "veo-3.1-fast-generate-001"],
        (P::Gemini, Music) => &["lyria-4", "lyria-3.5"],
        (P::Xai, Image) => &["grok-imagine-image-2.0"],
        (P::Xai, Video) => &["grok-imagine-video-1.5"],
        (P::Fal, Image) => &["fal-ai/flux-2-pro"],
        (P::Fal, Video) => &["fal-ai/veo3.1/fast"],
        (P::Fal, Music) => &["elevenlabs/music/v2.5"],
        (P::Fal, Sound) => &["elevenlabs/sound-effects/v3"],
        (P::Replicate, Image) => &["black-forest-labs/flux-2-pro"],
        (P::Replicate, Video) => &["google/veo-3.1"],
        (P::Replicate, Music) => &["google/lyria-3.5"],
        (P::Bfl, Image) => &["flux-2-pro"],
        (P::Bfl, Video) => &["flux-3.1-video"],
        (P::Stability, Music | Sound) => &["stable-audio-3"],
        (P::Elevenlabs, Image) => &["gpt-image-2.6-flare"],
        (P::Elevenlabs, Video) => &["veo-3.1-fast-generate-001"],
        (P::Elevenlabs, Music) => &["music_v2_5"],
        (P::Elevenlabs, Sound) => &["eleven_text_to_sound_v3"],
        (P::Elevenlabs, Speech) => &["eleven_v3", "eleven_multilingual_v2"],
        (P::Runway, Image) => &["gen4_image"],
        (P::Runway, Video) => &["gen4.5"],
        (P::Runway, Music) => &["eleven_music_v2_5"],
        (P::Runway, Sound) => &["eleven_text_to_sound_v2"],
        (P::Luma, Image) => &["uni-1"],
        (P::Luma, Video) => &["ray-3.2"],
        (P::Ideogram, Image) => &["ideogram-4-6"],
        (P::Ideogram, Video) => &["seedance-2-6"],
        (P::Recraft, Image) => &["recraftv4_1"],
        (P::Minimax, Image) => &["MiniMax-H3-Image"],
        (P::Minimax, Video) => &["MiniMax-H3"],
        (P::Zai, Image) => &["glm-image"],
        (P::Zai, Video) => &["cogvideox-3"],
        (P::Venice, Image) => &["seedream-v5-5"],
        (P::Venice, Video) => &["seedance-2-0-text-to-video-basic"],
        (P::Venice, Music) => &["elevenlabs-music-v2-5"],
        (P::Venice, Sound) => &["elevenlabs-sound-effects-v2"],
        (P::Deepinfra, Image) => &["black-forest-labs/FLUX-2-pro"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::super::{makes, shelf};
    use super::*;

    /// A favourite of a service whose models are written here is one of them, for that use.
    #[test]
    fn favourites_exist_and_make_what_they_are_for() {
        for kind in ProviderKind::ALL {
            let known = shelf::models(kind);
            for wanted in ModelUse::CREATING {
                let all = favourites(kind, wanted);
                assert!(
                    all.is_empty() || makes(kind).contains(&wanted),
                    "{kind:?} {wanted:?}"
                );
                let on_shelf = known.iter().any(|m| m.uses.contains(&wanted));
                for f in all.iter().filter(|_| on_shelf) {
                    assert!(
                        known.iter().any(|m| m.id == *f && m.uses.contains(&wanted)),
                        "{kind:?} {wanted:?}: {f}"
                    );
                }
            }
        }
    }
}
