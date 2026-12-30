//! Commands by email (C-001): every two minutes, read the unread messages of the accounts that
//! accept commands and start a run for each one from a listed sender that the receiving server
//! authenticated (see `bragnan_mail::inbound`). Refused messages are only recorded.

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::ways;
use bragnan_mail::{Settings, inbound};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub const COMMANDS_KIND: &str = "mail.commands";

/// Accounts looked at per tick; the least recently checked go first.
const ACCOUNTS_PER_TICK: i64 = 50;

pub struct Commands {
    pub envelope: Envelope,
    pub settings: Settings,
}

impl Handler for Commands {
    fn kind(&self) -> &'static str {
        COMMANDS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let envelope = self.envelope.clone();
        let settings = self.settings.clone();
        Box::pin(async move {
            let db = ctx.db().clone();
            let due = inbound::due(&db, ACCOUNTS_PER_TICK)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            for (scope, account) in due {
                let polled = match ways::mail(&db, scope, &envelope, &settings).await {
                    Ok(by) => inbound::poll(&db, &envelope, &by, scope, account).await,
                    Err(e) => Err(e),
                };
                let outcome = match polled {
                    Ok(o) => o,
                    Err(e) => {
                        // The account shows the problem in Settings; other accounts go on.
                        tracing::info!(%account, code = %e.fields.first().map(|f| f.code.as_str()).unwrap_or("-"), "email commands unavailable");
                        continue;
                    }
                };
                for refused in &outcome.refused {
                    tracing::info!(%account, reason = refused.reason, "email command refused");
                }
                for accepted in outcome.accepted {
                    let text = format!(
                        "(Request sent by email from {}.)\n\n{}",
                        accepted.sender, accepted.request
                    );
                    let input = StartRun {
                        text,
                        new_topic: true,
                        ..Default::default()
                    };
                    let started = match bragnan_agent::usual::given(&db, scope, input).await {
                        Ok(input) => runs::start(&db, scope, input).await,
                        Err(e) => Err(e),
                    };
                    match started {
                        Ok((run, _)) => {
                            if let Err(e) = inbound::attach_run(&db, scope, accepted.id, run.id).await {
                                tracing::warn!(error = %e, "could not link the email command to its run");
                            }
                        }
                        Err(e) => tracing::warn!(%account, error = %e, "email command not started"),
                    }
                }
            }
            Ok(())
        })
    }
}
