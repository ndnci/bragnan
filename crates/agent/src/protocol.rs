//! Wire protocol for runs. Strings are stable API values (snake_case), mirrored in the SDK.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    WaitingUser,
    Paused,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Queued => "queued",
            RunStatus::Running => "running",
            RunStatus::WaitingUser => "waiting_user",
            RunStatus::Paused => "paused",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => RunStatus::Queued,
            "running" => RunStatus::Running,
            "waiting_user" => RunStatus::WaitingUser,
            "paused" => RunStatus::Paused,
            "succeeded" => RunStatus::Succeeded,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            _ => return None,
        })
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    WaitingUser,
    Paused,
    Succeeded,
    Failed,
    Cancelled,
    /// An external side effect whose outcome is unknown: never retried blindly (ADR-0005).
    Uncertain,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            StepStatus::Pending => "pending",
            StepStatus::Running => "running",
            StepStatus::WaitingUser => "waiting_user",
            StepStatus::Paused => "paused",
            StepStatus::Succeeded => "succeeded",
            StepStatus::Failed => "failed",
            StepStatus::Cancelled => "cancelled",
            StepStatus::Uncertain => "uncertain",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            StepStatus::Succeeded | StepStatus::Failed | StepStatus::Cancelled | StepStatus::Uncertain
        )
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "pending" => StepStatus::Pending,
            "running" => StepStatus::Running,
            "waiting_user" => StepStatus::WaitingUser,
            "paused" => StepStatus::Paused,
            "succeeded" => StepStatus::Succeeded,
            "failed" => StepStatus::Failed,
            "cancelled" => StepStatus::Cancelled,
            "uncertain" => StepStatus::Uncertain,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Interpret,
    Context,
    Plan,
    Model,
    Tool,
    Approval,
    Delegate,
    Verify,
    Respond,
}

impl StepKind {
    pub fn as_str(self) -> &'static str {
        match self {
            StepKind::Interpret => "interpret",
            StepKind::Context => "context",
            StepKind::Plan => "plan",
            StepKind::Model => "model",
            StepKind::Tool => "tool",
            StepKind::Approval => "approval",
            StepKind::Delegate => "delegate",
            StepKind::Verify => "verify",
            StepKind::Respond => "respond",
        }
    }
}

/// Persisted event types. Token deltas are NOT persisted: they travel on the ephemeral channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventType {
    #[serde(rename = "run.status")]
    RunStatus,
    #[serde(rename = "step.created")]
    StepCreated,
    #[serde(rename = "step.updated")]
    StepUpdated,
    #[serde(rename = "message.created")]
    MessageCreated,
    #[serde(rename = "usage")]
    Usage,
    #[serde(rename = "plan.updated")]
    PlanUpdated,
    #[serde(rename = "approval.requested")]
    ApprovalRequested,
    #[serde(rename = "approval.resolved")]
    ApprovalResolved,
    /// A model failed before answering and the next model of the profile took over.
    #[serde(rename = "model.fallback")]
    ModelFallback,
    /// A model failed for a passing reason: the same call is made again after a wait.
    #[serde(rename = "model.retry")]
    ModelRetry,
    /// The run stopped before its end, and why: the answers to choose from to go on, or none when
    /// asking it to continue is enough.
    #[serde(rename = "run.choices")]
    RunChoices,
    /// A budget reached its alert threshold or its limit.
    #[serde(rename = "budget.alert")]
    BudgetAlert,
    /// The message was filed under a context (topic), and why.
    #[serde(rename = "context.routed")]
    ContextRouted,
    /// What was retrieved from memory and documents for this run.
    #[serde(rename = "memory.used")]
    MemoryUsed,
    /// The profile's light model took a simple request, or the run escalated to the main models.
    #[serde(rename = "model.routed")]
    ModelRouted,
    /// The pictures of the request were left out: which model does not see them, the words of its provider
    /// and the models that see (ADR-0145).
    #[serde(rename = "pictures.unseen")]
    PicturesUnseen,
    /// Places of the app the agent shows, with its words (`show_in_app`, ADR-0059).
    #[serde(rename = "guide.shown")]
    GuideShown,
    /// Files the agent created: images, videos, music, sounds, speech (ADR-0086), Office files (ADR-0162).
    #[serde(rename = "media.created")]
    MediaCreated,
    /// What the request may use changed: its budget, its time, deep research (ADR-0098).
    #[serde(rename = "run.limits")]
    RunLimits,
    /// What a long request found so far, in a few words (`share_progress`).
    #[serde(rename = "run.report")]
    RunReport,
    /// What it said or thought on the way to its answer (ADR-0236): `kind` is `said`, words written before its actions,
    /// which leave the answer they were shown in, or `thought`, where its provider gives it.
    #[serde(rename = "run.aloud")]
    RunAloud,
    /// The check of its answer before it is given (ADR-0237): its `state` (`listing`, `writing`, `checking`, `correcting`, `done` or
    /// `unavailable`), its `points`, with whether each holds and why not, and how many `corrections` were made.
    #[serde(rename = "run.check")]
    RunCheck,
}

impl EventType {
    pub fn as_str(self) -> &'static str {
        match self {
            EventType::RunStatus => "run.status",
            EventType::StepCreated => "step.created",
            EventType::StepUpdated => "step.updated",
            EventType::MessageCreated => "message.created",
            EventType::Usage => "usage",
            EventType::PlanUpdated => "plan.updated",
            EventType::ApprovalRequested => "approval.requested",
            EventType::ApprovalResolved => "approval.resolved",
            EventType::ModelFallback => "model.fallback",
            EventType::ModelRetry => "model.retry",
            EventType::RunChoices => "run.choices",
            EventType::BudgetAlert => "budget.alert",
            EventType::ContextRouted => "context.routed",
            EventType::MemoryUsed => "memory.used",
            EventType::ModelRouted => "model.routed",
            EventType::PicturesUnseen => "pictures.unseen",
            EventType::GuideShown => "guide.shown",
            EventType::MediaCreated => "media.created",
            EventType::RunLimits => "run.limits",
            EventType::RunReport => "run.report",
            EventType::RunAloud => "run.aloud",
            EventType::RunCheck => "run.check",
        }
    }
}

/// The answer being written: `message.delta` carries a piece of it, or all of it so far with `whole`.
/// Kept only until the answer is a message.
pub const DELTA_EVENT: &str = "message.delta";
/// A piece of what the model thinks, for those who watch now; whole in `run.aloud` once it is thought.
pub const THOUGHT_EVENT: &str = "thought.delta";
/// NOTIFY channels.
pub const EVENTS_CHANNEL: &str = "bragnan_run_events";
pub const DELTAS_CHANNEL: &str = "bragnan_run_deltas";
/// Something of a kind changed, for a person or a space (ADR-0189).
pub const CHANGES_CHANNEL: &str = "bragnan_changes";
