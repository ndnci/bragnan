//! The services that only create images, videos and sounds (ADR-0086): what each says and how is in
//! [`crate::media`]; only how each takes its key differs here.

use bragnan_net::reqwest::header;
use zeroize::Zeroizing;

use crate::media::{self, Source, Wire, Wish};
use crate::{
    BoxFuture, ChatProvider, ChatRequest, ChatStream, CreateRequest, Endpoint, ErrorKind, ModelInfo,
    Progress, ProviderConfig, ProviderError, ProviderKind, Speech, SpeechRequest, Started, Task, Voice,
    endpoint,
};

pub struct Studio {
    kind: ProviderKind,
    endpoint: Endpoint,
    key: Option<Zeroizing<String>>,
}

impl Studio {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        Ok(Self {
            kind: cfg.kind,
            endpoint: endpoint(&cfg)?,
            key: cfg.api_key,
        })
    }

    fn wire(&self) -> Result<Wire<'_>, ProviderError> {
        let key = self.key.as_deref().map(|k| k.trim()).unwrap_or_default();
        let (name, value) = match self.kind {
            ProviderKind::Fal => ("authorization", Zeroizing::new(format!("Key {key}"))),
            ProviderKind::Bfl => ("x-key", Zeroizing::new(key.to_owned())),
            ProviderKind::Elevenlabs => ("xi-api-key", Zeroizing::new(key.to_owned())),
            ProviderKind::Ideogram => ("api-key", Zeroizing::new(key.to_owned())),
            _ => ("authorization", Zeroizing::new(format!("Bearer {key}"))),
        };
        let mut value = header::HeaderValue::from_str(&value)
            .map_err(|_| ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters"))?;
        value.set_sensitive(true);
        let mut headers = header::HeaderMap::new();
        headers.insert(name, value);
        if self.kind == ProviderKind::Runway {
            headers.insert("x-runway-version", header::HeaderValue::from_static("2024-11-06"));
        }
        Ok(Wire {
            kind: self.kind,
            endpoint: &self.endpoint,
            headers,
            key: &self.key,
        })
    }
}

impl ChatProvider for Studio {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn chat(&self, _req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        let kind = self.kind;
        Box::pin(async move { Err(ProviderError::unsupported(kind, "conversations")) })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let mut models = media::models(&self.wire()?).await?;
            models.retain(|m| media::valid_model(&m.id));
            models.sort_by(|a, b| a.id.cmp(&b.id));
            models.dedup_by(|a, b| a.id == b.id);
            Ok(models)
        })
    }

    fn check_key(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            media::check_key(&self.wire()?).await?;
            self.models().await
        })
    }

    fn speak(&self, req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        Box::pin(async move {
            let wish = Wish::Speech {
                text: req.text,
                voice: Some(req.voice).filter(|v| !v.is_empty()),
            };
            let model = req.model;
            let nothing = || ProviderError::new(ErrorKind::Protocol, "no speech in the answer");
            let Started::Done(made) = self.create(CreateRequest { model, wish }).await? else {
                return Err(nothing());
            };
            match made.files.into_iter().next() {
                Some(media::Creation {
                    mime,
                    source: Source::Bytes(audio),
                }) => Ok(Speech {
                    mime: mime.unwrap_or_else(|| "audio/mpeg".into()),
                    audio,
                }),
                _ => Err(nothing()),
            }
        })
    }

    fn voices(&self) -> BoxFuture<'_, Result<Vec<Voice>, ProviderError>> {
        Box::pin(async move { media::voices(&self.wire()?).await })
    }

    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        Box::pin(async move { media::create(&self.wire()?, &req).await })
    }

    fn follow<'a>(&'a self, task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        Box::pin(async move { media::follow(&self.wire()?, task).await })
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        with_key: bool,
    ) -> BoxFuture<'a, Result<bragnan_net::reqwest::Response, ProviderError>> {
        Box::pin(async move { media::open(&self.wire()?, url, with_key, media::DOWNLOAD_TIMEOUT).await })
    }
}
