//! The client of LocalAI: installing, following, cancelling and removing models, what the machine
//! has, and the settings. Read from the source of the version in `localai.txt`.

use std::time::Duration;

use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::machine::Machine;
use crate::settings::{ModelSettings, ServiceSettings};

const TIMEOUT: Duration = Duration::from_secs(20);
/// Importing looks the address up online first.
const IMPORT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LocalAiError {
    /// It does not answer, or not as expected.
    #[error("the local models service does not answer")]
    Unreachable,
    #[error("the local models service refused the token")]
    Token,
    /// No such model, or no such job (it forgets them when it restarts).
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Refused(String),
}

/// Where a job of LocalAI stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// Percent, and the bytes of the file being downloaded when it says them.
    Working {
        percent: u8,
        received: u64,
        total: u64,
    },
    Done,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    /// Its size on the disk.
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Abilities {
    pub id: String,
    /// In LocalAI's words, without their `FLAG_`: `chat`, `embeddings`, `tts`, `transcript`,
    /// `image`...
    #[serde(default, rename = "capabilities")]
    pub can: Vec<String>,
    /// The context of one request in tokens, which LocalAI fits to the machine when nobody set it.
    #[serde(default, rename = "context_size")]
    pub context: Option<u64>,
}

#[derive(Clone)]
pub struct LocalAi {
    url: Url,
    token: Secret<String>,
}

impl std::fmt::Debug for LocalAi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalAi")
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

/// Names of models as LocalAI takes them in a path: no way up, no query.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 150
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '+'))
}

/// The address of a model on Hugging Face, as people copy it, in the form LocalAI takes:
/// `owner/model`, its page, or one of its files.
pub fn hub_address(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches('/');
    let path = [
        "https://huggingface.co/",
        "https://hf.co/",
        "huggingface://",
        "hf://",
        "hf.co/",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))
    .unwrap_or(t);
    let mut parts: Vec<&str> = path.split('?').next()?.split('/').collect();
    // `/blob/main/file` and `/resolve/main/file` are the page and the download of one file.
    if parts.len() > 4 && matches!(parts[2], "blob" | "resolve" | "tree") {
        parts.drain(2..4);
    } else if parts.len() > 2 && parts[2] == "tree" {
        parts.truncate(2);
    }
    let clean = |p: &&str| {
        !p.is_empty()
            && *p != ".."
            && p.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (parts.len() >= 2 && parts.len() <= 8 && parts.iter().all(clean))
        .then(|| format!("huggingface://{}", parts.join("/")))
}

fn short(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}

impl LocalAi {
    /// `url` is its address without a path, such as `http://models:8080`.
    pub fn new(url: &str, token: Secret<String>) -> Option<Self> {
        let url = bragnan_net::validate_url(url).ok()?;
        Some(Self { url, token })
    }

    /// Where its OpenAI API is.
    pub fn api_base(&self) -> String {
        self.url.join("v1").map(|u| u.to_string()).unwrap_or_default()
    }

    pub fn token(&self) -> &Secret<String> {
        &self.token
    }

    fn at(&self, path: &[&str]) -> Result<Url, LocalAiError> {
        let mut url = self.url.clone();
        url.path_segments_mut()
            .map_err(|()| LocalAiError::Unreachable)?
            .clear()
            .extend(path);
        Ok(url)
    }

    async fn ask(
        &self,
        method: reqwest::Method,
        url: Url,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, LocalAiError> {
        // The service is on the instance's own network.
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, timeout)
            .await
            .map_err(|_| LocalAiError::Unreachable)?;
        let mut req = client.request(method, url).bearer_auth(self.token.expose());
        if let Some(b) = body {
            req = req.json(b);
        }
        let res = req.send().await.map_err(|_| LocalAiError::Unreachable)?;
        let status = res.status().as_u16();
        let text = res.text().await.map_err(|_| LocalAiError::Unreachable)?;
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(value),
            401 | 403 => {
                tracing::error!("the local models service refused the token");
                Err(LocalAiError::Token)
            }
            404 => Err(LocalAiError::NotFound),
            _ => {
                let said = value["error"]["message"]
                    .as_str()
                    .or(value["error"].as_str())
                    .or(value["detail"].as_str())
                    .or(value["message"].as_str())
                    .unwrap_or("the local models service could not do this");
                Err(LocalAiError::Refused(short(said)))
            }
        }
    }

    async fn get(&self, path: &[&str]) -> Result<Value, LocalAiError> {
        self.ask(reqwest::Method::GET, self.at(path)?, None, TIMEOUT)
            .await
    }

    async fn post(&self, path: &[&str], body: Option<&Value>) -> Result<Value, LocalAiError> {
        self.ask(reqwest::Method::POST, self.at(path)?, body, TIMEOUT)
            .await
    }

    pub async fn healthy(&self) -> bool {
        self.get(&["readyz"]).await.is_ok()
    }

    /// What the machine has. `limit_mb` is the most memory the service may use, when it is set:
    /// LocalAI sees the memory of the whole machine.
    pub async fn machine(&self, limit_mb: Option<u64>) -> Result<Machine, LocalAiError> {
        const MB: u64 = 1024 * 1024;
        let v = self.get(&["api", "resources"]).await?;
        let at = |p: &str| v.pointer(p).and_then(Value::as_u64);
        let gpus = v["gpus"].as_array().cloned().unwrap_or_default();
        // A card that shares the memory of the machine adds none.
        let own: Vec<&Value> = gpus
            .iter()
            .filter(|g| !g["shared_memory"].as_bool().unwrap_or(false))
            .collect();
        let gpu_memory: u64 = own.iter().filter_map(|g| g["total_vram"].as_u64()).sum();
        let memory = at("/ram/total").unwrap_or(0) / MB;
        Ok(Machine {
            cores: at("/cpu/logical_cores")
                .and_then(|c| u32::try_from(c).ok())
                .unwrap_or(1),
            memory_mb: limit_mb.map_or(memory, |l| l.min(memory)),
            gpu: own
                .first()
                .filter(|_| gpu_memory > 0)
                .map(|g| short(g["name"].as_str().unwrap_or("GPU"))),
            gpu_memory_mb: gpu_memory / MB,
            disk_free_mb: at("/disk/available").map(|b| b / MB),
        })
    }

    /// The models it has, with the room each takes.
    pub async fn installed(&self) -> Result<Vec<Installed>, LocalAiError> {
        #[derive(Deserialize)]
        struct One {
            name: String,
            #[serde(default)]
            size_bytes: u64,
        }
        let v = self.get(&["api", "models", "storage"]).await?;
        let list: Vec<One> = serde_json::from_value(v["models"].clone()).unwrap_or_default();
        let mut out: Vec<Installed> = list
            .into_iter()
            .filter(|m| valid_name(&m.name))
            .map(|m| Installed {
                name: m.name,
                size: m.size_bytes,
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// What each installed model can be asked for.
    pub async fn abilities(&self) -> Result<Vec<Abilities>, LocalAiError> {
        let v = self.get(&["api", "models", "capabilities"]).await?;
        let mut all: Vec<Abilities> = serde_json::from_value(v["data"].clone()).unwrap_or_default();
        for can in all.iter_mut().flat_map(|a| &mut a.can) {
            *can = can.trim_start_matches("FLAG_").to_lowercase();
        }
        Ok(all)
    }

    fn job(v: &Value, key: &str) -> Result<Uuid, LocalAiError> {
        v[key]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or(LocalAiError::Unreachable)
    }

    /// Starts the installation of a model of the catalog; it goes on from what it had received.
    /// The build is the one of that name: LocalAI would otherwise pick another of its builds,
    /// larger or smaller than what the catalog says and the disk was checked for.
    pub async fn install(&self, name: &str) -> Result<Uuid, LocalAiError> {
        if !valid_name(name) {
            return Err(LocalAiError::NotFound);
        }
        let mut url = self.at(&["api", "models", "install", name])?;
        url.query_pairs_mut().append_pair("variant", name);
        let v = self.ask(reqwest::Method::POST, url, None, TIMEOUT).await?;
        Self::job(&v, "jobID")
    }

    /// Starts the installation of a model by its address (see [`hub_address`]).
    pub async fn import(&self, address: &str) -> Result<Uuid, LocalAiError> {
        let body = json!({ "uri": address, "preferences": {} });
        let url = self.at(&["models", "import-uri"])?;
        let v = self
            .ask(reqwest::Method::POST, url, Some(&body), IMPORT_TIMEOUT)
            .await?;
        Self::job(&v, "uuid")
    }

    pub async fn progress(&self, job: Uuid) -> Result<Progress, LocalAiError> {
        let v = self.get(&["models", "jobs", &job.to_string()]).await?;
        if v["cancelled"].as_bool() == Some(true) {
            return Ok(Progress::Cancelled);
        }
        if let Some(e) = v["error"].as_str().filter(|e| !e.is_empty()) {
            return Ok(Progress::Failed(short(e)));
        }
        if v["processed"].as_bool() == Some(true) {
            return Ok(Progress::Done);
        }
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        Ok(Progress::Working {
            percent: v["progress"].as_f64().unwrap_or(0.0).clamp(0.0, 100.0) as u8,
            received: n("current_bytes"),
            total: n("total_bytes"),
        })
    }

    pub async fn cancel(&self, job: Uuid) -> Result<(), LocalAiError> {
        self.post(&["api", "operations", &job.to_string(), "cancel"], None)
            .await
            .map(|_| ())
    }

    /// Deletes a model and the files no other model uses.
    pub async fn remove(&self, name: &str) -> Result<Uuid, LocalAiError> {
        if !valid_name(name) {
            return Err(LocalAiError::NotFound);
        }
        let v = self.post(&["api", "models", "delete", name], None).await?;
        Self::job(&v, "jobID")
    }

    // ── Settings ────────────────────────────────────────────────────────────

    pub async fn model_settings(&self, name: &str) -> Result<ModelSettings, LocalAiError> {
        if !valid_name(name) {
            return Err(LocalAiError::NotFound);
        }
        Ok(ModelSettings::read(&self.file(name).await?))
    }

    /// The model's file, which holds what was set. LocalAI's other answer about a model
    /// (`config-json`) is filled in with what it works out, as if somebody had chosen it.
    async fn file(&self, name: &str) -> Result<Value, LocalAiError> {
        let v = self.get(&["api", "models", "edit", name]).await?;
        let text = v["config"].as_str().unwrap_or_default();
        serde_saphyr::from_str(text).map_err(|e| {
            tracing::warn!(model = %name, error = %e, "the file of a model could not be read");
            LocalAiError::Refused("the file of this model could not be read".into())
        })
    }

    pub async fn set_model_settings(&self, name: &str, s: &ModelSettings) -> Result<(), LocalAiError> {
        if !valid_name(name) {
            return Err(LocalAiError::NotFound);
        }
        let now = self.file(name).await?;
        self.ask(
            reqwest::Method::PATCH,
            self.at(&["api", "models", "config-json", name])?,
            Some(&s.patch(&now)),
            TIMEOUT,
        )
        .await?;
        // The one in memory keeps the settings it was loaded with.
        let _ = self
            .post(&["backend", "shutdown"], Some(&json!({ "model": name })))
            .await;
        Ok(())
    }

    /// Lets LocalAI fit the context of a new model to this machine. Many entries of its index come
    /// with one of their own, up to 262,144 tokens, whatever the memory.
    pub async fn fit_context(&self, name: &str) -> Result<(), LocalAiError> {
        let now = self.model_settings(name).await?;
        if now.context.is_none() {
            return Ok(());
        }
        let fitted = ModelSettings { context: None, ..now };
        self.set_model_settings(name, &fitted).await
    }

    pub async fn service_settings(&self) -> Result<ServiceSettings, LocalAiError> {
        Ok(ServiceSettings::read(&self.get(&["api", "settings"]).await?))
    }

    pub async fn set_service_settings(&self, s: &ServiceSettings) -> Result<(), LocalAiError> {
        self.post(&["api", "settings"], Some(&s.body())).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leaves_its_place_in_a_path() {
        for ok in [
            "qwen3-8b",
            "Z-Image-Turbo",
            "dfm-mimir:vllm",
            "flux.1-dev",
            "a+b",
            "piper-tugão",
        ] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "..", "a/b", "a..b", ".hidden", "a?b", "a b", "a%2f"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn addresses_are_read_as_people_copy_them() {
        let file = "huggingface://Qwen/Qwen3-8B-GGUF/Qwen3-8B-Q4_K_M.gguf";
        for (text, want) in [
            ("Qwen/Qwen3-8B-GGUF", Some("huggingface://Qwen/Qwen3-8B-GGUF")),
            (
                " https://huggingface.co/Qwen/Qwen3-8B-GGUF/ ",
                Some("huggingface://Qwen/Qwen3-8B-GGUF"),
            ),
            (
                "https://huggingface.co/Qwen/Qwen3-8B-GGUF/tree/main",
                Some("huggingface://Qwen/Qwen3-8B-GGUF"),
            ),
            (
                "https://huggingface.co/Qwen/Qwen3-8B-GGUF/blob/main/Qwen3-8B-Q4_K_M.gguf",
                Some(file),
            ),
            (
                "https://huggingface.co/Qwen/Qwen3-8B-GGUF/resolve/main/Qwen3-8B-Q4_K_M.gguf?download=true",
                Some(file),
            ),
            ("https://evil.example/a/b", None),
            ("http://169.254.169.254/latest", None),
            ("file:///etc/passwd", None),
            ("Qwen", None),
            ("a/../b", None),
            ("", None),
        ] {
            assert_eq!(hub_address(text).as_deref(), want, "{text}");
        }
    }
}
