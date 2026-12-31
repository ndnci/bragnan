//! The instance's voice service (VO-001, ADR-0031): whisper.cpp and Piper on the instance's own
//! machine, at `BRAGNAN_VOICE_URL`. The service has no way out; models reach it from here, when an
//! administrator asks: each file comes from the catalog's pinned address through the egress
//! guard (every redirect checked again), and the service keeps it only when its size and SHA-256
//! match the catalog.

use std::sync::OnceLock;
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::who;

/// The job that installs a model (queue `default`).
pub const INSTALL_KIND: &str = "voice.install";

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogFile {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogModel {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub gender: Option<String>,
    pub files: Vec<CatalogFile>,
}

#[derive(Deserialize)]
struct CatalogDoc {
    models: Vec<CatalogModel>,
}

/// The models the service can run: the repository's catalog, the same file the service reads.
pub fn catalog() -> &'static [CatalogModel] {
    static CATALOG: OnceLock<Vec<CatalogModel>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str::<CatalogDoc>(include_str!("../../../services/voice/catalog.json"))
            .map(|d| d.models)
            .unwrap_or_default()
    })
}

pub fn model(id: &str) -> Option<&'static CatalogModel> {
    catalog().iter().find(|m| m.id == id)
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Hardware {
    pub arch: String,
    pub cores: u32,
    pub memory_mb: u64,
    /// Free space for models, when it can be read.
    pub disk_free_mb: Option<u64>,
    /// A GPU is present (this build does not use it).
    pub gpu: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Assessment {
    /// `suited`, `limited` or `not_recommended`.
    pub rating: String,
    /// Why, when not suited: `memory_low`, `memory_tight`, `cpu_few`, `disk_low`, `arch_untested`.
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Receiving {
    pub received: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LocalModel {
    pub id: String,
    /// `stt` (speech to text), `tts` (text to speech) or `who` (tells voices apart).
    pub kind: String,
    pub name: String,
    pub languages: Vec<String>,
    pub gender: Option<String>,
    pub license: String,
    pub source: String,
    /// Download size in bytes.
    pub size: u64,
    /// The memory it takes while it works, in megabytes; given back when nobody asks for it any more.
    #[serde(default)]
    pub ram_mb: Option<u32>,
    pub installed: bool,
    /// Progress while the files are being received.
    pub receiving: Option<Receiving>,
    pub assessment: Assessment,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LocalStatus {
    pub hardware: Hardware,
    pub models: Vec<LocalModel>,
    /// The speech-to-text model held in memory, if any.
    pub loaded: Option<String>,
    /// Requests running or waiting.
    pub busy: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Benchmark {
    /// Seconds of work.
    pub seconds: f64,
    /// Seconds of speech handled.
    pub audio_seconds: f64,
    /// Seconds of work per second of speech: below 1 keeps up with speaking.
    pub factor: f64,
}

#[derive(Clone)]
pub struct LocalVoice {
    url: Url,
    token: Secret<String>,
}

impl std::fmt::Debug for LocalVoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalVoice")
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

fn unavailable() -> Error {
    Error::new(
        ErrorKind::Unavailable,
        "The instance's voice service is not reachable.",
    )
}

impl LocalVoice {
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let v = cfg.voice.as_ref()?;
        Self::at(&v.url, v.token.clone())
    }

    /// The voice service at an address.
    pub fn at(url: &str, token: Secret<String>) -> Option<Self> {
        match bragnan_net::validate_url(url) {
            Ok(url) => Some(Self { url, token }),
            Err(_) => {
                tracing::error!("BRAGNAN_VOICE_URL is not a valid URL; the voice service is off");
                None
            }
        }
    }

    fn endpoint(&self, path: &str) -> Result<Url, Error> {
        self.url.join(path).map_err(|_| unavailable())
    }

    async fn client(&self, url: &Url, timeout: Duration) -> Result<reqwest::Client, Error> {
        // The service is on the instance's own network.
        bragnan_net::client_for(url, Policy::AllowPrivate, timeout)
            .await
            .map_err(|_| unavailable())
    }

    async fn call(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, Error> {
        let res = req
            .bearer_auth(self.token.expose())
            .send()
            .await
            .map_err(|_| unavailable())?;
        let status = res.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(res);
        }
        let body: Value = res.json().await.unwrap_or(Value::Null);
        let message = body["error"]
            .as_str()
            .unwrap_or("The voice service could not do this.")
            .chars()
            .take(300)
            .collect::<String>();
        Err(match status {
            401 => {
                tracing::error!("the voice service refused the token (BRAGNAN_VOICE_TOKEN differs)");
                unavailable()
            }
            404 => Error::new(ErrorKind::NotFound, message),
            413 => Error::new(ErrorKind::PayloadTooLarge, message),
            422 => Error::new(ErrorKind::Validation, message),
            429 => Error::new(ErrorKind::RateLimited, message),
            _ => Error::new(ErrorKind::Unavailable, message),
        })
    }

    /// Whether the service answers (no token needed).
    pub async fn healthy(&self) -> bool {
        let Ok(url) = self.endpoint("healthz") else {
            return false;
        };
        let Ok(client) = self.client(&url, Duration::from_secs(5)).await else {
            return false;
        };
        client
            .get(url)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    pub async fn status(&self) -> Result<LocalStatus, Error> {
        let url = self.endpoint("v1/status")?;
        let client = self.client(&url, Duration::from_secs(10)).await?;
        self.call(client.get(url))
            .await?
            .json()
            .await
            .map_err(|_| unavailable())
    }

    /// Sends a sound with what is asked of it, and reads the answer.
    async fn heard<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        asked: &[(&str, &str)],
        audio: Vec<u8>,
        time: Duration,
    ) -> Result<T, Error> {
        let mut url = self.endpoint(path)?;
        url.query_pairs_mut().extend_pairs(asked);
        let client = self.client(&url, time).await?;
        self.call(client.post(url).body(audio))
            .await?
            .json()
            .await
            .map_err(|_| unavailable())
    }

    pub async fn transcribe(
        &self,
        model: &str,
        audio: Vec<u8>,
        language: Option<&str>,
        preview: bool,
    ) -> Result<String, Error> {
        let mut asked = vec![("model", model)];
        asked.extend(language.map(|l| ("language", l)));
        asked.extend(preview.then_some(("preview", "1")));
        let v: Value = self
            .heard("v1/transcribe", &asked, audio, Duration::from_secs(300))
            .await?;
        Ok(v["text"].as_str().unwrap_or_default().to_owned())
    }

    /// What is said, and by which voice (ADR-0226).
    pub async fn who_said(&self, model: &str, who: &str, audio: Vec<u8>) -> Result<who::Said, Error> {
        let asked = [("model", model), ("voices", who)];
        self.heard("v1/transcribe", &asked, audio, Duration::from_secs(480))
            .await
    }

    /// Who speaks when, for words that are written down elsewhere.
    pub async fn voices(&self, who: &str, audio: Vec<u8>) -> Result<who::Heard, Error> {
        self.heard("v1/voices", &[("model", who)], audio, Duration::from_secs(300))
            .await
    }

    /// Reads text aloud: a WAV file.
    pub async fn speak(&self, voice: &str, text: &str, rate: f32) -> Result<Vec<u8>, Error> {
        let url = self.endpoint("v1/speak")?;
        let client = self.client(&url, Duration::from_secs(120)).await?;
        let res = self
            .call(
                client
                    .post(url)
                    .json(&serde_json::json!({ "voice": voice, "text": text, "rate": rate })),
            )
            .await?;
        Ok(res.bytes().await.map_err(|_| unavailable())?.to_vec())
    }

    pub async fn benchmark(&self, id: &str) -> Result<Benchmark, Error> {
        let url = self.endpoint(&format!("v1/models/{id}/benchmark"))?;
        let client = self.client(&url, Duration::from_secs(300)).await?;
        self.call(client.post(url))
            .await?
            .json()
            .await
            .map_err(|_| unavailable())
    }

    pub async fn remove(&self, id: &str) -> Result<(), Error> {
        model(id).ok_or_else(|| Error::new(ErrorKind::NotFound, "This model is not in the catalog."))?;
        let url = self.endpoint(&format!("v1/models/{id}"))?;
        let client = self.client(&url, Duration::from_secs(30)).await?;
        self.call(client.delete(url)).await?;
        Ok(())
    }

    /// Downloads a model's files and hands them to the service, which checks each one.
    pub async fn install(&self, id: &str) -> Result<(), Error> {
        let m =
            model(id).ok_or_else(|| Error::new(ErrorKind::NotFound, "This model is not in the catalog."))?;
        for f in &m.files {
            let source = download(&f.url, f.size).await?;
            let url = self.endpoint(&format!("v1/models/{}/files/{}", m.id, f.name))?;
            // Large files over a slow line: up to an hour each.
            let client = self.client(&url, Duration::from_secs(3600)).await?;
            let body = reqwest::Body::wrap_stream(source.bytes_stream().map_err(std::io::Error::other));
            self.call(
                client
                    .put(url)
                    .header(reqwest::header::CONTENT_LENGTH, f.size)
                    .body(body),
            )
            .await?;
        }
        Ok(())
    }
}

/// Opens a catalog file for reading: https only, public addresses only, redirects followed one
/// by one through the guard.
async fn download(raw: &str, size: u64) -> Result<reqwest::Response, Error> {
    bragnan_net::download::open(raw, size, Policy::PublicOnly, Duration::from_secs(3600))
        .await
        .map_err(|why| {
            Error::new(
                ErrorKind::Unavailable,
                format!("The model could not be downloaded: {why}."),
            )
        })
}

/// The model that tells voices apart, when it is installed.
pub fn pick_who(status: &LocalStatus) -> Option<String> {
    let m = status.models.iter().find(|m| m.kind == "who" && m.installed)?;
    Some(m.id.clone())
}

/// The speech-to-text models, the one to use first: fast and exact before slow, and exact before light.
const EARS: [&str; 4] = ["parakeet-ultra", "whisper-base", "whisper-small", "whisper-tiny"];

/// Whether a model understands a language. Nothing is known of a language nobody named: only a model that understands
/// them all is sure to.
fn understands(m: &LocalModel, language: Option<&str>) -> bool {
    m.languages
        .iter()
        .any(|l| l == "multi" || language.is_some_and(|spoken| same_speech(l, spoken)))
}

/// The speech-to-text model to use: the one chosen when it is installed and understands this language, else the best
/// installed one that does. When none does, one that does not is no better than none, unless the language is not known.
pub fn pick_stt(status: &LocalStatus, chosen: Option<&str>, language: Option<&str>) -> Option<String> {
    let ears = || status.models.iter().filter(|m| m.kind == "stt" && m.installed);
    let fit = || ears().filter(|m| understands(m, language));
    let best = |of: Vec<&LocalModel>| {
        EARS.iter()
            .find_map(|id| of.iter().find(|m| m.id == *id))
            .or_else(|| of.first())
            .map(|m| m.id.clone())
    };
    let named = chosen.and_then(|c| {
        fit()
            .find(|m| m.id == c)
            .or_else(|| ears().find(|m| m.id == c && language.is_none()))
    });
    named
        .map(|m| m.id.clone())
        .or_else(|| best(fit().collect()))
        .or_else(|| language.is_none().then(|| best(ears().collect())).flatten())
}

/// The voice to use: the one chosen when installed, else an installed voice of the language,
/// a female one first.
pub fn pick_voice(status: &LocalStatus, chosen: Option<&str>, language: Option<&str>) -> Option<String> {
    let voices: Vec<&LocalModel> = status
        .models
        .iter()
        .filter(|m| m.kind == "tts" && m.installed)
        .collect();
    if let Some(c) = chosen.and_then(|c| voices.iter().find(|m| m.id == c)) {
        return Some(c.id.clone());
    }
    let of_language: Vec<&&LocalModel> = voices
        .iter()
        .filter(|m| language.is_none_or(|l| m.languages.iter().any(|x| x == l)))
        .collect();
    of_language
        .iter()
        .find(|m| m.gender.as_deref() == Some("female"))
        .or_else(|| of_language.first())
        .map(|m| m.id.clone())
        .or_else(|| voices.first().map(|m| m.id.clone()))
}

/// A voice that speaks this language, the chosen one first; none rather than a voice of another language.
pub fn voice_of(status: &LocalStatus, chosen: Option<&str>, language: &str) -> Option<String> {
    let speaks = |m: &LocalModel| {
        m.kind == "tts" && m.installed && m.languages.iter().any(|l| same_speech(l, language))
    };
    let chosen = chosen.filter(|c| status.models.iter().any(|m| m.id == **c && speaks(m)));
    let some = status.models.iter().filter(|m| speaks(m));
    chosen.map(str::to_owned).or_else(|| {
        some.clone()
            .find(|m| m.gender.as_deref() == Some("female"))
            .or_else(|| some.clone().next())
            .map(|m| m.id.clone())
    })
}

/// The two writings of Norwegian are spoken by the same voices.
fn same_speech(a: &str, b: &str) -> bool {
    let base = |l: &str| {
        if matches!(l, "nb" | "nn") {
            "no".to_owned()
        } else {
            l.to_owned()
        }
    };
    base(a) == base(b)
}

/// Installs a model in the background (the download may take minutes): payload `{"model": id}`.
pub struct Install {
    pub voice: Option<LocalVoice>,
}

impl bragnan_queue::Handler for Install {
    fn kind(&self) -> &'static str {
        INSTALL_KIND
    }

    fn handle(
        &self,
        job: bragnan_queue::ClaimedJob,
        ctx: bragnan_queue::JobContext,
    ) -> bragnan_queue::HandlerFuture {
        let voice = self.voice.clone();
        Box::pin(async move {
            let Some(voice) = voice else {
                return Err(bragnan_queue::JobError::Permanent(
                    "the voice service is not set up".into(),
                ));
            };
            let id = job.payload["model"].as_str().unwrap_or_default().to_owned();
            tokio::select! {
                r = voice.install(&id) => r.map_err(|e| match e.kind {
                    ErrorKind::NotFound | ErrorKind::Validation => bragnan_queue::JobError::Permanent(e.message),
                    _ => bragnan_queue::JobError::Retryable(e.message),
                }),
                () = ctx.cancel.cancelled() => Err(bragnan_queue::JobError::Retryable("stopped".into())),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(models: &[(&str, &str, &str, &str)]) -> LocalStatus {
        LocalStatus {
            hardware: Hardware {
                arch: "x64".into(),
                cores: 4,
                memory_mb: 8000,
                disk_free_mb: Some(10_000),
                gpu: false,
            },
            models: models
                .iter()
                .map(|(id, kind, lang, gender)| LocalModel {
                    id: (*id).into(),
                    kind: (*kind).into(),
                    name: (*id).into(),
                    languages: vec![(*lang).into()],
                    gender: Some((*gender).into()),
                    license: "CC0".into(),
                    source: String::new(),
                    size: 1,
                    ram_mb: None,
                    installed: true,
                    receiving: None,
                    assessment: Assessment {
                        rating: "suited".into(),
                        reasons: vec![],
                    },
                })
                .collect(),
            loaded: None,
            busy: 0,
        }
    }

    #[test]
    fn the_catalog_is_read_and_every_file_is_pinned() {
        assert!(catalog().len() >= 25);
        for m in catalog() {
            for f in &m.files {
                assert!(f.url.starts_with("https://"), "{}", f.url);
                assert_eq!(f.sha256.len(), 64);
                assert!(f.size > 0);
            }
        }
        assert!(model("whisper-base").is_some());
        assert!(model("nothing").is_none());
    }

    #[test]
    fn defaults_prefer_the_chosen_model_then_a_female_voice_of_the_language() {
        let s = status(&[
            ("whisper-tiny", "stt", "multi", ""),
            ("whisper-base", "stt", "multi", ""),
            ("joe", "tts", "en", "male"),
            ("gilles", "tts", "fr", "male"),
            ("siwis", "tts", "fr", "female"),
        ]);
        assert_eq!(pick_stt(&s, None, None).as_deref(), Some("whisper-base"));
        assert_eq!(
            pick_stt(&s, Some("whisper-tiny"), Some("ja")).as_deref(),
            Some("whisper-tiny")
        );
        assert_eq!(
            pick_stt(&s, Some("whisper-small"), None).as_deref(),
            Some("whisper-base")
        );
        assert_eq!(pick_voice(&s, None, Some("fr")).as_deref(), Some("siwis"));
        assert_eq!(
            pick_voice(&s, Some("gilles"), Some("fr")).as_deref(),
            Some("gilles")
        );
        assert_eq!(pick_voice(&s, None, Some("en")).as_deref(), Some("joe"));
        // No voice of the language: any installed one rather than silence.
        assert_eq!(pick_voice(&s, None, Some("de")).as_deref(), Some("joe"));
        assert_eq!(pick_stt(&status(&[]), None, None), None);
        // For somebody who understands nothing else, no voice rather than one of another language.
        assert_eq!(voice_of(&s, Some("gilles"), "fr").as_deref(), Some("gilles"));
        assert_eq!(voice_of(&s, Some("gilles"), "en").as_deref(), Some("joe"));
        assert_eq!(voice_of(&s, Some("gilles"), "de"), None);
    }

    #[test]
    fn a_model_is_not_asked_for_a_language_it_does_not_know() {
        let both = status(&[
            ("whisper-tiny", "stt", "multi", ""),
            ("parakeet-ultra", "stt", "fr", ""),
        ]);
        let ear = |s: &LocalStatus, chosen, language| pick_stt(s, chosen, language);
        assert_eq!(ear(&both, None, Some("fr")).as_deref(), Some("parakeet-ultra"));
        assert_eq!(ear(&both, None, Some("ja")).as_deref(), Some("whisper-tiny"));
        // Chosen by somebody who speaks another language now.
        assert_eq!(
            ear(&both, Some("parakeet-ultra"), Some("ja")).as_deref(),
            Some("whisper-tiny")
        );
        assert_eq!(
            ear(&both, Some("parakeet-ultra"), None).as_deref(),
            Some("parakeet-ultra")
        );
        // Nobody said which language it is.
        assert_eq!(ear(&both, None, None).as_deref(), Some("whisper-tiny"));
        let alone = status(&[("parakeet-ultra", "stt", "fr", "")]);
        assert_eq!(ear(&alone, None, None).as_deref(), Some("parakeet-ultra"));
        assert_eq!(ear(&alone, None, Some("ja")), None);
    }

    #[test]
    fn the_models_that_listen_are_those_of_the_catalog() {
        for id in EARS {
            assert_eq!(model(id).map(|m| m.kind.as_str()), Some("stt"), "{id}");
        }
    }
}
