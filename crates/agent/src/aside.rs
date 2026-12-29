//! A short request to a model, aside from the conversation: it has no tool and no history, is waited for a
//! limited time, and is reserved against the budgets and recorded like every model call of its run.

use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err};
use bragnan_providers::{
    ChatEvent, ChatMessage, ChatProvider, ChatRequest, Part, ProviderError, Role, Usage,
};
use futures_util::StreamExt;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::executor::Candidate;
use crate::runs::Run;
use crate::usage::{self, BudgetHit, CallRecord, CallUsage, Hold};

/// What a picture counts for before the model says it.
const PICTURE_TOKENS: u64 = 1_600;

pub(crate) struct Aside {
    pub instructions: &'static str,
    pub prompt: Vec<Part>,
    pub max_tokens: u32,
    pub timeout: Duration,
}

/// Why there is no answer.
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// A spending limit refused the call: nothing was sent.
    Budget(Box<BudgetHit>),
    Provider(ProviderError),
    /// The model did not answer in time.
    Late,
    /// The model called a tool, though it has none.
    Strange,
    Internal(Error),
}

impl From<Error> for Unanswered {
    fn from(e: Error) -> Self {
        Self::Internal(e)
    }
}

/// Who is asked, and the run it counts for.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub db: &'a Db,
    pub scope: Scope,
    pub run: &'a Run,
    pub step_id: Option<Uuid>,
    pub provider: &'a dyn ChatProvider,
    pub model: &'a str,
    /// `None` for the offline model of test and demo mode (nothing to bill).
    pub provider_id: Option<Uuid>,
}

impl<'a> Asked<'a> {
    pub fn new(
        db: &'a Db,
        scope: Scope,
        run: &'a Run,
        step_id: Option<Uuid>,
        candidate: &'a Candidate,
    ) -> Self {
        Self {
            db,
            scope,
            run,
            step_id,
            provider: candidate.provider.as_ref(),
            model: &candidate.model,
            provider_id: candidate.provider_id,
        }
    }

    /// Asks within its time and the budgets, and records what it used.
    pub async fn answer(&self, aside: &Aside) -> Result<String, Unanswered> {
        let reservation = self.hold(aside).await?;
        let answered = match tokio::time::timeout(aside.timeout, self.ask(aside)).await {
            Ok(answered) => answered,
            Err(_) => Err(Unanswered::Late),
        };
        let (text, reported, usd_micros) = match answered {
            Ok(a) => a,
            Err(e) => {
                if let Err(e) = usage::release(self.db, self.scope, self.run.id, reservation).await {
                    tracing::warn!(error = %e.message, "a call aside: releasing the budget hold failed");
                }
                return Err(e);
            }
        };
        let call = match reported {
            Some(u) => CallUsage {
                tokens_in: u.input_tokens,
                tokens_out: u.output_tokens,
                cached: u.cached_input_tokens,
                cache_write: u.cache_write_input_tokens,
                reasoning: u.reasoning_tokens,
                usd_micros,
                ..CallUsage::default()
            },
            None => CallUsage {
                tokens_in: aside.tokens_in(),
                tokens_out: usage::estimate_tokens(text.chars().count()),
                estimated: true,
                usd_micros,
                ..CallUsage::default()
            },
        };
        let record = CallRecord {
            run: self.run,
            step_id: self.step_id,
            provider_id: self.provider_id,
            model: self.model,
            usage: call,
            reservation: Some(reservation),
        };
        if let Err(e) = usage::record(self.db, self.scope, record).await {
            tracing::warn!(error = %e.message, "a call aside: recording its usage failed");
        }
        Ok(text)
    }

    /// Reserves the cost of the call at most against the budgets.
    async fn hold(&self, aside: &Aside) -> Result<Uuid, Unanswered> {
        let worst = CallUsage {
            tokens_in: aside.tokens_in(),
            tokens_out: u64::from(aside.max_tokens),
            estimated: true,
            ..CallUsage::default()
        };
        let micros = match self.provider_id {
            Some(id) => {
                let mut tx = self.db.scoped(self.scope).await?;
                let currency = usage::instance_currency(&mut tx).await?;
                let price = usage::price_at(&mut tx, id, self.model, OffsetDateTime::now_utc()).await?;
                tx.commit().await.map_err(db_err)?;
                price
                    .filter(|p| p.currency == currency)
                    .map_or(0, |p| p.cost(&worst))
            }
            None => 0,
        };
        let tokens = (worst.tokens_in + worst.tokens_out) as i64;
        match usage::reserve(self.db, self.scope, self.run.id, micros, tokens).await? {
            Hold::Granted(id) => Ok(id),
            Hold::Refused(hit) => Err(Unanswered::Budget(Box::new(hit))),
        }
    }

    /// The answer of the model, with its usage and its cost as it says them.
    async fn ask(&self, aside: &Aside) -> Result<(String, Option<Usage>, Option<i64>), Unanswered> {
        let request = ChatRequest {
            model: self.model.to_string(),
            system: Some(aside.instructions.into()),
            context: None,
            reuse_history: false,
            brief: true,
            thinking: None,
            show_thoughts: false,
            session: Some(self.run.conversation_id.to_string()),
            messages: vec![ChatMessage {
                role: Role::User,
                parts: aside.prompt.clone(),
            }],
            max_tokens: aside.max_tokens,
            temperature: Some(0.0),
            tools: Vec::new(),
        };
        let mut stream = self.provider.chat(request).await.map_err(Unanswered::Provider)?;
        let (mut text, mut reported, mut cost) = (String::new(), None, None);
        while let Some(event) = stream.next().await {
            match event.map_err(Unanswered::Provider)? {
                ChatEvent::Delta(d) => text.push_str(&d),
                ChatEvent::Usage(u) => reported = Some(u),
                ChatEvent::Cost { usd_micros } => cost = Some(usd_micros),
                // The usage may follow: the stream ends by itself.
                ChatEvent::Done { .. } | ChatEvent::Thought(_) => {}
                ChatEvent::ToolCall { .. } => return Err(Unanswered::Strange),
            }
        }
        Ok((text, reported, cost))
    }
}

impl Aside {
    fn tokens_in(&self) -> u64 {
        let (mut chars, mut pictures) = (self.instructions.len(), 0);
        for part in &self.prompt {
            match part {
                Part::Text { text } => chars += text.chars().count(),
                Part::Image { .. } => pictures += 1,
                _ => {}
            }
        }
        usage::estimate_tokens(chars) + pictures * PICTURE_TOKENS
    }
}
