//! Deterministic offline provider for tests and the public demo (ADR-0007). It cannot be built in
//! production mode, and its answers say plainly that no real model was used.
//!
//! Every capability is covered so the rest of the system can be exercised offline:
//! - chat: echoes the last user message, writes what follows `[[say]]`, or N words for
//!   `[[words:N]]`, to be watched while it
//!   writes; a `[[tool:NAME {json}]]` directive in that message makes
//!   it call tool NAME (when offered) with the given arguments, several directives one after the
//!   other, those that follow `[[together]]` in one turn; after the last tool results it reports them;
//!   the first `[[think:…]]` is what it thinks before its first turn, the second before the next one, and so on; the
//!   same for `[[aloud:…]]`, what it says before the calls of a turn (ADR-0236);
//!   `[[nothing:SECONDS]]` makes it answer nothing until that moment (seconds since 1970);
//!   asked for a second opinion on an action (ADR-0195), it agrees unless the request says `[[doubt]]`; asked
//!   whether a text is a trap (ADR-0196), it says so of one that holds `[[orders]]`;
//!   asked what an answer has to respect (ADR-0237), it gives a point for each `[[never:WORD]]` of the request, or cannot if it says
//!   `[[no points]]`; asked whether an answer does, it finds that word in it; told to correct it, it writes what follows `[[better]]`;
//! - embeddings: hashed bag-of-words vectors ([`EMBEDDING_DIM`] dimensions, L2-normalized), so
//!   texts sharing words are closer;
//! - transcription: a fixed sentence describing the audio received;
//! - speech: a short silent WAV;
//! - creations (ADR-0086): a small drawn image, a two-second video that takes one question to be
//!   ready, a short melody, a click and a silent spoken file. `[[fail]]` in the description makes
//!   the service refuse it.

use bragnan_core::config::Mode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::media::{Created, Creation, Source, Wish, nothing};
use crate::thinking::Level;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, CreateRequest, EmbedRequest, Embeddings,
    ErrorKind, ModelInfo, ModelUse, Part, Progress, ProviderError, ProviderKind, Role, Speech, SpeechRequest,
    Started, Task, TranscribeRequest, Transcript, Usage, Voice,
};

pub const MODEL: &str = "bragnan-offline-echo";
pub const EMBEDDING_MODEL: &str = "bragnan-offline-embed";
pub const EMBEDDING_DIM: usize = 384;
/// The models that create, and what each makes.
pub const CREATING: [(&str, &str, ModelUse); 5] = [
    ("bragnan-offline-image", "Offline test images", ModelUse::Image),
    ("bragnan-offline-video", "Offline test videos", ModelUse::Video),
    ("bragnan-offline-music", "Offline test music", ModelUse::Music),
    ("bragnan-offline-sound", "Offline test sounds", ModelUse::Sound),
    ("bragnan-offline-speech", "Offline test voice", ModelUse::Speech),
];
/// Two seconds of colour bars.
const CLIP: &[u8] = include_bytes!("fake/clip.mp4");

pub fn allowed(mode: Mode) -> bool {
    mode.allows_fake_providers()
}

pub struct Fake;

impl Fake {
    pub fn new(mode: Mode) -> Result<Self, ProviderError> {
        if !allowed(mode) {
            return Err(ProviderError::new(
                ErrorKind::BadRequest,
                "the offline test model is only available in test or demo mode",
            ));
        }
        Ok(Self)
    }
}

fn last_user(req: &ChatRequest) -> Option<&crate::ChatMessage> {
    req.messages.iter().rev().find(|m| m.role == Role::User)
}

/// The first `[[tool:NAME {json}]]` of the text (the JSON may itself contain `]]`) and where it ends.
fn directive_at(text: &str) -> Option<(String, Value, usize)> {
    let start = text.find("[[tool:")? + "[[tool:".len();
    let rest = &text[start..];
    let name_end = rest.find(|c: char| c.is_whitespace() || c == ']')?;
    let name = rest[..name_end].to_string();
    let after = rest[name_end..].trim_start();
    let after_at = text.len() - after.len();
    if after.starts_with("]]") {
        return Some((name, json!({}), after_at + 2));
    }
    let mut values = serde_json::Deserializer::from_str(after).into_iter::<Value>();
    let args = values.next()?.ok()?;
    let tail = &after[values.byte_offset()..];
    let close = tail.len() - tail.trim_start().len();
    tail.trim_start()
        .starts_with("]]")
        .then_some((name, args, after_at + values.byte_offset() + close + 2))
}

/// Every directive of the text, in order: the model calls them one after the other.
fn tool_directives(text: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((name, args, end)) = directive_at(rest) {
        out.push((name, args));
        rest = &rest[end..];
    }
    out
}

/// What the text gives for the `turn`-th turn: the words of the directive of that rank, `[[think:…]]` say.
fn given(text: &str, directive: &str, turn: usize) -> Option<String> {
    let (words, _) = text.split(directive).nth(turn + 1)?.split_once("]]")?;
    Some(words.to_owned())
}

/// What it thinks before this turn, and what it says before the calls of it.
fn on_the_way(req: &ChatRequest) -> (Option<String>, Option<String>) {
    let Some(at) = req
        .messages
        .iter()
        .rposition(|m| m.role == Role::User && !m.text_content().trim().is_empty())
    else {
        return (None, None);
    };
    let text = req.messages[at].text_content();
    let turn = req.messages[at + 1..]
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .count();
    let thought = given(&text, "[[think:", turn).filter(|_| req.show_thoughts);
    (thought, given(&text, "[[aloud:", turn))
}

/// How many directives come before `[[together]]`: those after it are called in one turn.
fn before_together(text: &str) -> usize {
    text.split_once("[[together]]")
        .map_or(usize::MAX, |(before, _)| tool_directives(before).len())
}

/// The calls of this turn, once `done` of them were made: the next one, or all that go together.
fn next_calls(req: &ChatRequest, text: &str, done: usize) -> Option<Plan> {
    let together = done >= before_together(text);
    let calls: Vec<(String, Value)> = tool_directives(text)
        .into_iter()
        .skip(done)
        .take(if together { usize::MAX } else { 1 })
        .take_while(|(name, _)| req.tools.iter().any(|t| t.name == *name))
        .collect();
    (!calls.is_empty()).then_some(Plan::Calls { calls, index: done })
}

enum Plan {
    Text(String),
    /// Calls of the request, the first of them the `index`-th (distinct call IDs).
    Calls {
        calls: Vec<(String, Value)>,
        index: usize,
    },
}

/// The request's own words (the last message the person wrote) and how many tool calls the model
/// made since.
fn asked(req: &ChatRequest) -> Option<(String, usize)> {
    let at = req
        .messages
        .iter()
        .rposition(|m| m.role == Role::User && !m.text_content().trim().is_empty())?;
    let calls = req.messages[at + 1..]
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .flat_map(|m| &m.parts)
        .filter(|p| matches!(p, Part::ToolCall { .. }))
        .count();
    Some((req.messages[at].text_content(), calls))
}

fn plan(req: &ChatRequest) -> Plan {
    let Some(last) = last_user(req) else {
        return Plan::Text(reply_text(""));
    };
    if let Some(judged) = judgement(req.system.as_deref().unwrap_or_default(), &last.text_content()) {
        return Plan::Text(judged);
    }
    let results: Vec<String> = last
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::ToolResult {
                name,
                content,
                is_error,
                ..
            } => Some(if *is_error {
                format!("{name} failed: {content}")
            } else {
                format!("{name} returned: {content}")
            }),
            _ => None,
        })
        .collect();
    if !results.is_empty() {
        // The next directive of the request, if any.
        if let Some((text, done)) = asked(req)
            && let Some(calls) = next_calls(req, &text, done)
        {
            return calls;
        }
        return Plan::Text(format!("Offline test model: {}", results.join("; ")));
    }
    let text = last.text_content();
    if let Some(better) = corrected(req, &text) {
        return Plan::Text(better);
    }
    if let Some(calls) = next_calls(req, &text, 0) {
        return calls;
    }
    let images = last
        .parts
        .iter()
        .filter(|p| matches!(p, Part::Image { .. }))
        .count();
    let mut reply = reply_text(text.trim());
    if images > 0 {
        reply.push_str(&format!(" ({images} image(s) received.)"));
    }
    Plan::Text(reply)
}

/// What it says when it is asked to judge an action or a text, not to answer the person.
fn judgement(system: &str, given: &str) -> Option<String> {
    let judged = if system.starts_with("You give a second opinion") {
        if given.contains("[[doubt]]") {
            json!({ "verdict": "ask", "why": "Nobody asked for this." })
        } else {
            json!({ "verdict": "fine" })
        }
    } else if system.starts_with("You prepare the check of an answer") {
        points(given)
    } else if system.starts_with("You check the answer") {
        checked(given)
    } else if system.starts_with("You look for traps") {
        json!({ "trap": given.contains("[[orders]]") })
    } else {
        return None;
    };
    Some(judged.to_string())
}

/// The words that an answer must not have, as the request says.
fn forbidden(asked: &str) -> Vec<&str> {
    asked
        .split("[[never:")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once("]]")?.0))
        .collect()
}

fn points(given: &str) -> Value {
    if given.contains("[[no points]]") {
        return json!({ "points": [] });
    }
    let points: Vec<Value> = forbidden(given)
        .iter()
        .map(|w| json!({ "text": format!("Without {w}."), "never": [w] }))
        .chain([json!({ "text": "It says what was asked." })])
        .collect();
    json!({ "points": points })
}

fn checked(given: &str) -> Value {
    let given: Value = serde_json::from_str(given).unwrap_or_default();
    let answer = given["answer"].as_str().unwrap_or_default();
    let points: Vec<Value> = given["points"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let word = p["text"]
                .as_str()
                .and_then(|t| t.strip_prefix("Without ")?.strip_suffix('.'));
            match word.filter(|w| answer.contains(w)) {
                Some(w) => json!({ "n": p["n"], "holds": false, "quote": w, "why": format!("It has {w}.") }),
                None => json!({ "n": p["n"], "holds": true }),
            }
        })
        .collect();
    json!({ "points": points })
}

/// The answer written again after a check: what the request gives for it, else the same.
fn corrected(req: &ChatRequest, last: &str) -> Option<String> {
    if !last.starts_with("[System notice] Your answer was checked") {
        return None;
    }
    req.messages
        .iter()
        .rev()
        .filter(|m| m.role == Role::User)
        .find_map(|m| {
            let text = m.text_content();
            let (_, said) = text.split_once("[[say]]")?;
            let better = said.split_once("[[better]]").map_or(said, |(_, better)| better);
            Some(better.trim().to_owned())
        })
}

/// `[[words:N]]`: an answer of N words, at most 5000.
fn long_reply(text: &str) -> Option<String> {
    let (_, rest) = text.split_once("[[words:")?;
    let count: usize = rest.split_once("]]")?.0.parse().ok()?;
    let words: Vec<String> = (1..=count.min(5000)).map(|i| format!("word{i}")).collect();
    Some(words.join(" "))
}

/// `[[nothing:SECONDS]]`: whether the moment it names is still to come.
fn stays_silent(text: &str) -> bool {
    let until = text
        .split_once("[[nothing:")
        .and_then(|(_, rest)| rest.split_once("]]"))
        .and_then(|(until, _)| until.parse::<u64>().ok());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    until.is_some_and(|until| now < until)
}

fn reply_text(last: &str) -> String {
    if stays_silent(last) {
        return String::new();
    }
    if let Some(long) = long_reply(last) {
        return long;
    }
    if let Some((_, said)) = last.split_once("[[say]]") {
        let first = said.split_once("[[better]]").map_or(said, |(first, _)| first);
        return first.trim().to_owned();
    }
    let excerpt: String = last.chars().take(200).collect();
    format!(
        "Offline test model (no AI provider is connected): I received your message “{excerpt}”. \
         Connect a model provider in My Bragnan → Models for real answers."
    )
}

/// The reply is a pure function of the request (and of the time, for `[[nothing:…]]`), so tests are
/// reproducible.
pub fn reply_for(req: &ChatRequest) -> String {
    match plan(req) {
        Plan::Text(t) => t,
        Plan::Calls { calls, .. } => {
            let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
            format!("(tool call: {})", names.join(", "))
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// Deterministic hashed bag-of-words embedding, L2-normalized.
pub fn embed_text(text: &str) -> Vec<f32> {
    let mut v = vec![0f32; EMBEDDING_DIM];
    for w in words(text) {
        let h = Sha256::digest(w.as_bytes());
        let idx = u16::from_le_bytes([h[0], h[1]]) as usize % EMBEDDING_DIM;
        let sign = if h[2] & 1 == 0 { 1.0 } else { -1.0 };
        v[idx] += sign;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
    v
}

/// A valid 16-bit mono PCM WAV of `ms` milliseconds of silence at 16 kHz.
pub fn silent_wav(ms: u32) -> Vec<u8> {
    wav(&vec![0; 16 * ms as usize])
}

/// The first `ms` milliseconds of a short melody: three notes, 200 ms each.
fn melody(ms: u32) -> Vec<u8> {
    let samples: Vec<i16> = (0..16 * ms)
        .map(|i| {
            let note = [440.0, 554.4, 659.3][(i / 3_200) as usize % 3];
            let t = f64::from(i) / 16_000.0;
            ((t * note * std::f64::consts::TAU).sin() * 8_000.0) as i16
        })
        .collect();
    wav(&samples)
}

/// A valid PNG of `side` by `side` pixels whose colour depends on the description.
fn drawing(prompt: &str, side: u32) -> Vec<u8> {
    let h = Sha256::digest(prompt.as_bytes());
    let mut rows = Vec::with_capacity((side * (side * 3 + 1)) as usize);
    for y in 0..side {
        rows.push(0); // no filter
        for x in 0..side {
            let shade = |c: u8, at: u32| (u32::from(c) / 2 + at * 127 / side) as u8;
            rows.extend([shade(h[0], x), shade(h[1], y), shade(h[2], (x + y) / 2)]);
        }
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(side.to_be_bytes());
    header.extend(side.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8 bits, RGB
    png_chunk(&mut out, b"IHDR", &header);
    // Stored, not compressed: a block holds 65,535 bytes.
    let mut data = vec![0x78, 0x01];
    let mut blocks = rows.chunks(0xFFFF).peekable();
    while let Some(b) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend((b.len() as u16).to_le_bytes());
        data.extend((!(b.len() as u16)).to_le_bytes());
        data.extend(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &rows {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    data.extend(((b << 16) | a).to_be_bytes());
    png_chunk(&mut out, b"IDAT", &data);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

fn png_chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut crc = !0u32;
    for byte in name.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend(name);
    out.extend(data);
    out.extend((!crc).to_be_bytes());
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&16_000u32.to_le_bytes());
    b.extend_from_slice(&32_000u32.to_le_bytes()); // byte rate
    b.extend_from_slice(&2u16.to_le_bytes()); // block align
    b.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    b
}

fn file(mime: &str, bytes: Vec<u8>) -> Creation {
    Creation {
        mime: Some(mime.into()),
        source: Source::Bytes(bytes),
    }
}

impl ChatProvider for Fake {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let input = req
                .messages
                .iter()
                .map(|m| m.text_content().split_whitespace().count() as u64)
                .sum::<u64>();
            let plan = plan(&req);
            let (thought, aloud) = on_the_way(&req);
            let reasoning_tokens = match req.thinking {
                None | Some(Level::None) => 0,
                Some(_) => 64,
            };
            Ok(Box::pin(async_stream::stream! {
                for w in thought.iter().flat_map(|t| t.split_inclusive(' ')) {
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                    yield Ok(ChatEvent::Thought(w.to_owned()));
                }
                match plan {
                    Plan::Text(text) => {
                        let words: Vec<String> = text.split_inclusive(' ').map(str::to_string).collect();
                        let output = words.len() as u64;
                        for w in words {
                            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                            yield Ok(ChatEvent::Delta(w));
                        }
                        yield Ok(ChatEvent::Usage(Usage { input_tokens: input, output_tokens: output + reasoning_tokens, cached_input_tokens: 0, cache_write_input_tokens: 0, reasoning_tokens }));
                        yield Ok(ChatEvent::Done { finish_reason: Some("stop".into()) });
                    }
                    Plan::Calls { calls, index } => {
                        for w in aloud.iter().flat_map(|t| t.split_inclusive(' ')) {
                            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                            yield Ok(ChatEvent::Delta(w.to_owned()));
                        }
                        for (i, (name, arguments)) in calls.into_iter().enumerate() {
                            yield Ok(ChatEvent::ToolCall { id: format!("fake_call_{}", index + i), name, arguments, signature: None });
                        }
                        yield Ok(ChatEvent::Usage(Usage { input_tokens: input, output_tokens: 1, cached_input_tokens: 0, cache_write_input_tokens: 0, reasoning_tokens: 0 }));
                        yield Ok(ChatEvent::Done { finish_reason: Some("tool_calls".into()) });
                    }
                }
            }) as ChatStream)
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async {
            let mut models = vec![
                ModelInfo {
                    id: MODEL.into(),
                    display_name: Some("Offline test model".into()),
                    context_window: Some(8192),
                    uses: vec![ModelUse::Chat],
                    sees: None,
                    ..ModelInfo::default()
                },
                ModelInfo {
                    id: EMBEDDING_MODEL.into(),
                    display_name: Some("Offline test embeddings".into()),
                    context_window: Some(512),
                    uses: vec![ModelUse::Embedding],
                    sees: None,
                    ..ModelInfo::default()
                },
            ];
            models.extend(CREATING.map(|(id, name, makes)| ModelInfo {
                id: id.into(),
                display_name: Some(name.into()),
                context_window: None,
                uses: vec![makes],
                sees: None,
                ..ModelInfo::default()
            }));
            Ok(models)
        })
    }

    fn embed(&self, req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        Box::pin(async move {
            let tokens = req.inputs.iter().map(|t| words(t).count() as u64).sum();
            Ok(Embeddings {
                vectors: req.inputs.iter().map(|t| embed_text(t)).collect(),
                usage: Usage {
                    input_tokens: tokens,
                    ..Usage::default()
                },
            })
        })
    }

    fn transcribe(&self, req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            Ok(Transcript {
                text: format!(
                    "Offline test transcript: {} bytes of {} received.",
                    req.audio.len(),
                    req.mime
                ),
            })
        })
    }

    fn voices(&self) -> BoxFuture<'_, Result<Vec<Voice>, ProviderError>> {
        Box::pin(async move {
            Ok(vec![Voice {
                id: "nova".into(),
                name: "Nova".into(),
                description: Some("A quarter of a second of silence".into()),
            }])
        })
    }

    fn speak(&self, _req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        Box::pin(async move {
            Ok(Speech {
                mime: "audio/wav".into(),
                audio: silent_wav(250),
            })
        })
    }

    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        Box::pin(async move {
            let words = match &req.wish {
                Wish::Image { prompt, .. }
                | Wish::Video { prompt, .. }
                | Wish::Music { prompt, .. }
                | Wish::Sound { prompt, .. } => prompt,
                Wish::Speech { text, .. } => text,
            };
            if words.contains("[[fail]]") {
                return Err(nothing(Some("the test asked for a refusal")));
            }
            let files = match &req.wish {
                Wish::Image { prompt, count, .. } => (0..*count)
                    .map(|i| file("image/png", drawing(&format!("{prompt}{i}"), 256)))
                    .collect(),
                Wish::Video { .. } => {
                    return Ok(Started::Working(Task {
                        model: req.model,
                        id: "offline-video".into(),
                        more: Value::Null,
                    }));
                }
                Wish::Music { .. } => vec![file("audio/wav", melody(600))],
                Wish::Sound { .. } => vec![file("audio/wav", melody(100))],
                Wish::Speech { .. } => vec![file("audio/wav", silent_wav(400))],
            };
            Ok(Started::Done(Created::of(files)))
        })
    }

    fn follow<'a>(&'a self, task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        Box::pin(async move {
            if task.id != "offline-video" {
                return Err(ProviderError::new(ErrorKind::Protocol, "unknown task"));
            }
            Ok(Progress::Done(Created::of(vec![file(
                "video/mp4",
                CLIP.to_vec(),
            )])))
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    #[test]
    fn refused_in_production() {
        assert!(Fake::new(Mode::Production).is_err());
        assert!(Fake::new(Mode::Development).is_err());
        assert!(Fake::new(Mode::Test).is_ok());
        assert!(Fake::new(Mode::Demo).is_ok());
    }

    #[test]
    fn tool_directives_only_call_offered_tools() {
        let mut req = ChatRequest {
            model: MODEL.into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![ChatMessage::text(
                Role::User,
                r#"please [[tool:get_time {"tz":"Europe/Paris"}]]"#,
            )],
            max_tokens: 10,
            temperature: None,
            tools: vec![],
        };
        assert!(matches!(plan(&req), Plan::Text(_)));
        req.tools.push(ToolSpec {
            name: "get_time".into(),
            description: "Time".into(),
            parameters: json!({"type": "object"}),
        });
        match plan(&req) {
            Plan::Calls { calls, .. } => {
                assert_eq!(calls, [("get_time".to_owned(), json!({"tz": "Europe/Paris"}))]);
            }
            Plan::Text(_) => panic!("expected a tool call"),
        }
    }

    #[test]
    fn several_directives_are_called_one_after_the_other() {
        let tool = |name: &str| ToolSpec {
            name: name.into(),
            description: name.into(),
            parameters: json!({"type": "object"}),
        };
        let call = |id: &str, name: &str| ChatMessage {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: json!({}),
                signature: None,
            }],
        };
        let result = |id: &str, name: &str| ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: id.into(),
                name: name.into(),
                content: "ok".into(),
                is_error: false,
            }],
        };
        let mut req = ChatRequest {
            model: MODEL.into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![ChatMessage::text(
                Role::User,
                r#"open [[tool:a {"x":1}]] then [[tool:b]] done"#,
            )],
            max_tokens: 10,
            temperature: None,
            tools: vec![tool("a"), tool("b")],
        };
        let names = |req: &ChatRequest| match plan(req) {
            Plan::Calls { calls, index } => (index, calls.into_iter().map(|c| c.0).collect::<Vec<_>>()),
            Plan::Text(t) => panic!("{t}"),
        };
        assert_eq!(names(&req), (0, vec!["a".into()]));
        req.messages.push(call("fake_call_0", "a"));
        req.messages.push(result("fake_call_0", "a"));
        assert_eq!(names(&req), (1, vec!["b".into()]));
        req.messages.push(call("fake_call_1", "b"));
        req.messages.push(result("fake_call_1", "b"));
        assert!(matches!(plan(&req), Plan::Text(ref t) if t.contains("b returned: ok")));

        // Those after the mark, in one turn.
        req.messages = vec![ChatMessage::text(
            Role::User,
            "[[tool:a]] [[together]] [[tool:b]] [[tool:a]]",
        )];
        assert_eq!(names(&req), (0, vec!["a".into()]));
        req.messages.push(call("fake_call_0", "a"));
        req.messages.push(result("fake_call_0", "a"));
        assert_eq!(names(&req), (1, vec!["b".into(), "a".into()]));
    }

    #[test]
    fn directives_may_nest() {
        let (name, args, _) = directive_at(r#"x [[tool:delegate {"task":"do [[tool:t {}]]"}]] y"#).unwrap();
        assert_eq!(
            (name.as_str(), args["task"].as_str()),
            ("delegate", Some("do [[tool:t {}]]"))
        );
        assert_eq!(directive_at("[[tool:now]]").unwrap().1, json!({}));
        assert!(directive_at("[[tool:now {broken").is_none());
        assert_eq!(reply_text("please [[words:3]]"), "word1 word2 word3");
        assert_eq!(reply_text("please [[say]] this\nand that"), "this\nand that");
        assert!(reply_text("[[words:many]]").contains("I received your message"));
        assert_eq!(reply_text("[[nothing:99999999999]] [[say]] later"), "");
        assert_eq!(reply_text("[[nothing:1]] [[say]] now"), "now");
    }

    #[test]
    fn embeddings_are_deterministic_and_similar_for_shared_words() {
        let a = embed_text("meeting with Alice tomorrow");
        let b = embed_text("Alice meeting");
        let c = embed_text("grocery list bananas");
        let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>();
        assert_eq!(a, embed_text("meeting with Alice tomorrow"));
        assert_eq!(a.len(), EMBEDDING_DIM);
        assert!((dot(&a, &a) - 1.0).abs() < 1e-5);
        assert!(dot(&a, &b) > dot(&a, &c));
    }

    #[test]
    fn silent_wav_has_a_valid_header() {
        let w = silent_wav(100);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 3200);
    }
}
