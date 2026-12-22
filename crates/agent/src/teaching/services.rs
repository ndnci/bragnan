// cspell:ignore gguf
//! The services that train a small model on examples (ADR-0114, level 2): Together AI, and a LocalAI of
//! the administrator's own.
//!
//! Written from their documentation and sources (Together's API reference and LocalAI 5.3.0, checked
//! 2026-12-22), and tried against a stand-in only: until someone confirms one with an account, the screen
//! says so. A key only ever goes to the service it was given for.

use std::time::Duration;

use bragnan_core::config::TeachingConfig;
use bragnan_net::reqwest::{Client as Http, Method, RequestBuilder, StatusCode, multipart};
use bragnan_net::{Policy, Url, client_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::tools::web::bounded;

/// An answer, at most.
const MAX_ANSWER: usize = 4 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(60);
/// Times the examples are gone through.
const EPOCHS: u32 = 3;
/// What Together charges at least for one training.
const LEAST_MICROS: i64 = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = TeachingServiceName)]
pub enum Service {
    /// Together AI, paid by whoever runs the instance.
    Together,
    /// A LocalAI of theirs.
    Localai,
}

impl Service {
    /// The models it can start from: every one Together lists for this kind of training on text.
    pub fn bases(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Together => TOGETHER,
            Self::Localai => LOCALAI,
        }
    }

    /// Whether `base` can be asked of it. LocalAI takes any model of Hugging Face.
    pub fn takes(self, base: &str) -> bool {
        match self {
            Self::Together => self.bases().iter().any(|(id, _)| *id == base),
            Self::Localai => hugging_face(base),
        }
    }
}

/// `owner/name`, as Hugging Face writes them.
fn hugging_face(id: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && !p.starts_with(['.', '-'])
            && !p.contains("..")
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    id.len() <= 200 && id.split_once('/').is_some_and(|(o, n)| part(o) && part(n))
}

/// The smallest first: they are the cheapest to train and to run.
const TOGETHER: &[(&str, &str)] = &[
    ("Qwen/Qwen3.5-4B", "Qwen3.5 4B"),
    (
        "meta-llama/Meta-Llama-3.1-8B-Instruct-Reference",
        "Llama 3.1 8B Instruct",
    ),
    ("Qwen/Qwen3.5-9B", "Qwen3.5 9B"),
    ("openai/gpt-oss-20b", "GPT-OSS 20B"),
    ("google/gemma-4-26B-A4B-it", "Gemma 4 26B A4B"),
    ("Qwen/Qwen3.5-27B", "Qwen3.5 27B"),
    ("Qwen/Qwen3.6-27B", "Qwen3.6 27B"),
    ("Qwen/Qwen3.8-27B", "Qwen3.8 27B"),
    (
        "nvidia/NVIDIA-Nemotron-3.5-Lightning-30B-A3B",
        "Nemotron 3.5 Lightning 30B A3B",
    ),
    ("google/gemma-4-31B-it", "Gemma 4 31B"),
    ("Qwen/Qwen3.5-35B-A3B", "Qwen3.5 35B A3B"),
    ("Qwen/Qwen3.6-35B-A3B", "Qwen3.6 35B A3B"),
    ("mistralai/Mixtral-8x7B-Instruct-v0.1", "Mixtral 8x7B Instruct"),
    (
        "meta-llama/Llama-3.3-70B-Instruct-Reference",
        "Llama 3.3 70B Instruct",
    ),
    (
        "meta-llama/Llama-4-Scout-17B-16E-Instruct",
        "Llama 4 Scout 17B 16E",
    ),
    ("openai/gpt-oss-120b", "GPT-OSS 120B"),
    ("Qwen/Qwen3.5-122B-A10B", "Qwen3.5 122B A10B"),
    ("Qwen/Qwen3.5-397B-A17B", "Qwen3.5 397B A17B"),
    (
        "meta-llama/Llama-4-Maverick-17B-128E-Instruct",
        "Llama 4 Maverick 17B 128E",
    ),
    ("deepseek-ai/DeepSeek-V4-Flash", "DeepSeek V4 Flash"),
    ("deepseek-ai/DeepSeek-V4-Flash-0731", "DeepSeek V4 Flash 0731"),
    ("deepseek-ai/DeepSeek-V3.1", "DeepSeek V3.1"),
    ("moonshotai/Kimi-K2.6", "Kimi K2.6"),
    ("moonshotai/Kimi-K2.7-Code", "Kimi K2.7 Code"),
    ("zai-org/GLM-5.1", "GLM 5.1"),
    ("zai-org/GLM-5.2", "GLM 5.2"),
    ("zai-org/GLM-5.3", "GLM 5.3"),
];

/// Those a single graphics card can train; any other name of Hugging Face is accepted.
const LOCALAI: &[(&str, &str)] = &[
    ("Qwen/Qwen3.5-4B", "Qwen3.5 4B"),
    ("Qwen/Qwen3.5-9B", "Qwen3.5 9B"),
    ("openai/gpt-oss-20b", "GPT-OSS 20B"),
    ("google/gemma-4-26B-A4B-it", "Gemma 4 26B A4B"),
];

/// Why a call gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Asking again would not help: a code, and what the service said.
    Refused(&'static str, Option<String>),
    /// It did not answer, or not now.
    Away(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    Waiting,
    Good,
    Bad(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// Percent done, when it says.
    Going(Option<i16>),
    /// The name of the result.
    Done(String),
    Failed(Option<String>),
    Cancelled,
}

/// One question and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub question: String,
    pub answer: String,
}

/// One service, as the instance sets it up.
pub struct Client {
    pub service: Service,
    url: String,
    key: Option<String>,
    policy: Policy,
}

fn clipped(s: &str) -> Option<String> {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then(|| s.chars().take(400).collect())
}

/// What a refusal says: `{"error": "…"}` or `{"error": {"message": "…"}}`.
fn words(v: &Value) -> Option<String> {
    let e = &v["error"];
    clipped(
        e.as_str()
            .or_else(|| e["message"].as_str())
            .or_else(|| v["message"].as_str())?,
    )
}

/// Dollars as the service writes them, in millionths, never rounded down.
fn micros(dollars: f64) -> Option<i64> {
    (dollars.is_finite() && (0.0..1_000_000.0).contains(&dollars)).then(|| (dollars * 1e6).ceil() as i64)
}

fn an_id(v: &Value) -> Result<String, Fault> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 200 && !s.contains(['/', '?', '#', '%', ' ']))
        .map(str::to_owned)
        .ok_or(Fault::Refused("odd_answer", None))
}

impl Client {
    /// The service, when the instance has it.
    pub fn of(cfg: &TeachingConfig, service: Service) -> Option<Self> {
        match service {
            Service::Together => cfg.together.as_ref().map(|t| Self {
                service,
                // Only tests move it, to this computer.
                policy: if t.url.starts_with("https://") {
                    Policy::PublicOnly
                } else {
                    Policy::AllowPrivate
                },
                url: t.url.clone(),
                key: Some(t.api_key.expose().clone()),
            }),
            Service::Localai => cfg.localai.as_ref().map(|l| Self {
                service,
                policy: Policy::AllowPrivate,
                url: l.url.clone(),
                key: l.api_key.as_ref().map(|k| k.expose().clone()),
            }),
        }
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        with: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> Result<Value, Fault> {
        let away = |e: String| Fault::Away(e);
        let url = Url::parse(&format!("{}{path}", self.url)).map_err(|e| away(e.to_string()))?;
        let http: Http = client_for(&url, self.policy, PATIENCE)
            .await
            .map_err(|e| away(e.to_string()))?;
        let mut req = http.request(method, url);
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        // The address may hold nothing secret, but an error must not name it either way.
        let res = with(req)
            .send()
            .await
            .map_err(|e| away(e.without_url().to_string()))?;
        let status = res.status();
        let body = bounded(res, MAX_ANSWER)
            .await
            .ok_or_else(|| away("the answer broke off".into()))?;
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if status.is_success() {
            return if v.is_object() || v.is_array() {
                Ok(v)
            } else {
                Err(Fault::Refused("odd_answer", None))
            };
        }
        Err(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Fault::Refused("key_refused", words(&v)),
            StatusCode::PAYMENT_REQUIRED => Fault::Refused("no_credit", words(&v)),
            // LocalAI says so while its add-ons are off.
            StatusCode::SERVICE_UNAVAILABLE if self.service == Service::Localai => {
                Fault::Refused("no_addons", words(&v))
            }
            s if s.is_server_error()
                || matches!(s, StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT) =>
            {
                Fault::Away(format!("{s} {}", words(&v).unwrap_or_default()))
            }
            _ => Fault::Refused("refused", words(&v)),
        })
    }

    async fn get(&self, path: &str) -> Result<Value, Fault> {
        self.call(Method::GET, path, |r| r).await
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, Fault> {
        self.call(Method::POST, path, |r| r.json(body)).await
    }

    /// The examples, one per line, as the service reads them. `task` comes before each question.
    pub fn lines(&self, task: &str, examples: &[Pair]) -> Vec<u8> {
        let mut out = Vec::new();
        for e in examples {
            let line = match self.service {
                Service::Together => json!({ "messages": [
                    { "role": "system", "content": task },
                    { "role": "user", "content": e.question },
                    { "role": "assistant", "content": e.answer },
                ] }),
                Service::Localai => json!({ "instruction": task, "input": e.question, "output": e.answer }),
            };
            out.extend_from_slice(line.to_string().as_bytes());
            out.push(b'\n');
        }
        out
    }

    /// Sends the examples. Returns how the service names them.
    pub async fn upload(&self, lines: Vec<u8>) -> Result<String, Fault> {
        let part = multipart::Part::bytes(lines).file_name("examples.jsonl");
        match self.service {
            Service::Together => {
                let form = multipart::Form::new()
                    .text("purpose", "fine-tune")
                    .text("file_name", "examples.jsonl")
                    .text("file_type", "jsonl")
                    .part("file", part);
                let v = self
                    .call(Method::POST, "/v1/files/upload", |r| r.multipart(form))
                    .await?;
                an_id(&v["id"])
            }
            Service::Localai => {
                let form = multipart::Form::new().part("file", part);
                let v = self
                    .call(Method::POST, "/api/fine-tuning/datasets", |r| r.multipart(form))
                    .await?;
                v["path"]
                    .as_str()
                    .filter(|p| !p.is_empty() && p.len() <= 1000)
                    .map(str::to_owned)
                    .ok_or(Fault::Refused("odd_answer", None))
            }
        }
    }

    /// Whether the service accepts the examples.
    pub async fn checked(&self, file: &str) -> Result<Checked, Fault> {
        if self.service == Service::Localai {
            return Ok(Checked::Good);
        }
        let v = self.get(&format!("/v1/files/{file}")).await?;
        Ok(match v["processing_status"].as_str().unwrap_or_default() {
            "COMPLETED" => Checked::Good,
            "FAILED" | "INVALID_FORMAT" => {
                Checked::Bad(v["validation_report"]["error"].as_str().and_then(clipped))
            }
            _ => Checked::Waiting,
        })
    }

    fn training(&self, file: &str, base: &str) -> Value {
        json!({
            "training_file": file, "model": base, "n_epochs": EPOCHS,
            "training_method": { "method": "sft", "train_on_inputs": "auto" },
            "training_type": { "type": "Lora", "lora_r": 8, "lora_alpha": 16 },
        })
    }

    /// What it will cost, in millionths of a dollar; `None` where nothing is billed.
    pub async fn price(&self, file: &str, base: &str) -> Result<Option<i64>, Fault> {
        if self.service == Service::Localai {
            return Ok(None);
        }
        let v = self
            .post("/v1/fine-tunes/estimate-price", &self.training(file, base))
            .await?;
        // Without a price, the limit the person gave cannot be kept: nothing starts.
        if v["estimation_available"].as_bool() != Some(true) {
            return Err(Fault::Refused(
                "no_price",
                v["unavailable_reason"].as_str().and_then(clipped),
            ));
        }
        let price = v["estimated_total_price"]
            .as_f64()
            .and_then(micros)
            .ok_or(Fault::Refused("no_price", None))?;
        if v["allowed_to_proceed"].as_bool() == Some(false) {
            return Err(Fault::Refused("no_credit", None));
        }
        Ok(Some(price.max(LEAST_MICROS)))
    }

    /// Starts the training. Returns its id there.
    pub async fn start(&self, file: &str, base: &str, name: &str) -> Result<String, Fault> {
        match self.service {
            Service::Together => {
                let mut ask = self.training(file, base);
                ask["suffix"] = json!(name);
                an_id(&self.post("/v1/fine-tunes", &ask).await?["id"])
            }
            Service::Localai => {
                let ask = json!({
                    "model": base, "backend": "trl", "training_method": "sft", "training_type": "lora",
                    "adapter_rank": 8, "adapter_alpha": 16, "num_epochs": EPOCHS, "dataset_source": file,
                });
                an_id(&self.post("/api/fine-tuning/jobs", &ask).await?["id"])
            }
        }
    }

    /// The training already started on these examples, when the answer to [`Client::start`] was lost.
    pub async fn find(&self, file: &str) -> Result<Option<String>, Fault> {
        let v = match self.service {
            Service::Together => self.get("/v1/fine-tunes").await?,
            Service::Localai => self.get("/api/fine-tuning/jobs").await?,
        };
        let all = v.as_array().or_else(|| v["data"].as_array());
        // An answer that cannot be read must not lead to a second training.
        let all = all.ok_or(Fault::Refused("odd_answer", None))?;
        all.iter()
            .find(|j| match self.service {
                Service::Together => j["training_file"].as_str() == Some(file),
                Service::Localai => j["config"]["dataset_source"].as_str() == Some(file),
            })
            .map(|j| an_id(&j["id"]))
            .transpose()
    }

    /// Where the training is. LocalAI makes the result once it is told its `name`; without one, a finished
    /// training is only said to be finished.
    pub async fn look(&self, job: &str, base: &str, name: Option<&str>) -> Result<Look, Fault> {
        match self.service {
            Service::Together => {
                let v = self.get(&format!("/v1/fine-tunes/{job}")).await?;
                Ok(match v["status"].as_str().unwrap_or_default() {
                    "completed" => match v["model_object_name"]
                        .as_str()
                        .or_else(|| v["model_output_name"].as_str())
                        .filter(|m| !m.is_empty() && m.chars().count() <= 300)
                    {
                        Some(m) => Look::Done(m.to_owned()),
                        None => return Err(Fault::Refused("odd_answer", None)),
                    },
                    "error" => Look::Failed(words(&v)),
                    "cancelled" => Look::Cancelled,
                    _ => Look::Going(None),
                })
            }
            Service::Localai => {
                let path = format!("/api/fine-tuning/jobs/{job}");
                let v = self.get(&path).await?;
                let said = |k: &str| v[k].as_str().and_then(clipped);
                Ok(match v["status"].as_str().unwrap_or_default() {
                    "failed" => Look::Failed(said("message")),
                    "stopped" => Look::Cancelled,
                    "completed" => match (v["export_status"].as_str().unwrap_or_default(), name) {
                        (_, None) => Look::Done(job.to_owned()),
                        ("completed", Some(name)) => {
                            Look::Done(said("export_model_name").unwrap_or_else(|| name.to_owned()))
                        }
                        ("failed", _) => Look::Failed(said("export_message")),
                        ("exporting", _) => Look::Going(Some(95)),
                        (_, Some(name)) => {
                            self.export(&path, base, name).await?;
                            Look::Going(Some(90))
                        }
                    },
                    _ => Look::Going(None),
                })
            }
        }
    }

    /// Asks LocalAI to make a model it can run from the last state of the training.
    async fn export(&self, path: &str, base: &str, name: &str) -> Result<(), Fault> {
        let v = self.get(&format!("{path}/checkpoints")).await?;
        let last = v["checkpoints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["path"].as_str().is_some_and(|p| !p.is_empty()))
            .max_by_key(|c| c["step"].as_i64().unwrap_or(0))
            .ok_or(Fault::Refused("odd_answer", None))?;
        let ask = json!({
            "name": name, "checkpoint_path": last["path"], "export_format": "gguf",
            "quantization_method": "q4_k_m", "model": base,
        });
        self.post(&format!("{path}/export"), &ask).await.map(drop)
    }

    pub async fn cancel(&self, job: &str) -> Result<(), Fault> {
        let path = match self.service {
            Service::Together => format!("/v1/fine-tunes/{job}/cancel"),
            Service::Localai => format!("/api/fine-tuning/jobs/{job}/stop"),
        };
        self.post(&path, &json!({})).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_price_is_never_rounded_down() {
        assert_eq!(micros(5.000_000_1), Some(5_000_001));
        assert_eq!((micros(f64::NAN), micros(-1.0), micros(1e9)), (None, None, None));
    }

    #[test]
    fn a_base_model_is_one_the_service_has() {
        assert!(Service::Together.takes("Qwen/Qwen3.5-9B"));
        assert!(!Service::Together.takes("someone/else"));
        assert!(Service::Localai.takes("someone/else-1.5_b"));
        for wrong in ["", "gpt", "a/b/c", "../x", "a/..", "a/b c", "https://x/y"] {
            assert!(!Service::Localai.takes(wrong), "{wrong}");
        }
        for s in [Service::Together, Service::Localai] {
            assert!(s.bases().iter().all(|(id, _)| s.takes(id)));
        }
    }

    #[test]
    fn an_id_never_changes_the_address_asked() {
        assert!(an_id(&json!("ft-1a2b")).is_ok());
        for wrong in [json!("../files"), json!("a?b"), json!(""), json!(3)] {
            assert!(an_id(&wrong).is_err(), "{wrong}");
        }
    }
}
