//! What a person gives every new request unless they choose otherwise for it (ADR-0269): how much it thinks, a deep
//! research, a check of the answer, everything accepted, a budget and a time. The message boxes of the apps show it before the request is sent;
//! a message written in a chat app or by email has no such box, so it is given here.

use bragnan_core::access::Capability;
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err};
use bragnan_identity::preferences::Preferences;
use bragnan_providers::Thinking;

use crate::runs::StartRun;

/// The request, with what this person usually gives. What their role no longer allows is left out: the request starts
/// all the same.
pub async fn given(db: &Db, scope: Scope, input: StartRun) -> Result<StartRun, Error> {
    let mut tx = db.scoped(scope).await?;
    let usual = bragnan_identity::profile::preferences(&mut tx).await?;
    let may_research = bragnan_db::capabilities(&mut tx)
        .await?
        .has(Capability::DeepResearch);
    tx.commit().await.map_err(db_err)?;
    Ok(with(input, &usual, may_research))
}

fn with(input: StartRun, usual: &Preferences, may_research: bool) -> StartRun {
    // A group tied to a shared space is answered for everybody in it: what one of them prefers is not for the others. The
    // first talk, where the assistant asks a few short questions, needs nothing.
    if input.space.is_some() || input.introduction {
        return input;
    }
    // What they ask for goes before what they usually give: one that takes its time is not a quick one.
    let takes_time =
        input.research || input.self_check || input.goal.is_some() || input.thinking == Some(Thinking::Deep);
    let fast = input.fast || (usual.usual_fast && !takes_time);
    StartRun {
        fast,
        research: input.research || (usual.usual_research && may_research && !fast),
        thinking: input
            .thinking
            .or_else(|| Thinking::parse(&usual.usual_thinking).filter(|_| !fast)),
        self_check: input.self_check || (usual.usual_check && !fast),
        // A conversation that goes on is as they left it.
        accept_all: input
            .accept_all
            .or((usual.usual_accept_all && input.conversation_id.is_none()).then_some(true)),
        budget_micros: input
            .budget_micros
            .or((usual.usual_budget_micros > 0).then_some(usual.usual_budget_micros)),
        time_limit_min: input
            .time_limit_min
            .or((usual.usual_minutes > 0).then_some(usual.usual_minutes)),
        ..input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usual() -> Preferences {
        Preferences {
            usual_thinking: "deep".into(),
            usual_research: true,
            usual_check: true,
            usual_accept_all: true,
            usual_budget_micros: 500_000,
            usual_minutes: 30,
            ..Preferences::default()
        }
    }

    #[test]
    fn a_request_is_given_what_they_usually_give() {
        let run = with(StartRun::default(), &usual(), true);
        assert!(run.research && run.self_check);
        assert_eq!(run.accept_all, Some(true));
        assert_eq!(run.thinking, Some(Thinking::Deep));
        assert_eq!((run.budget_micros, run.time_limit_min), (Some(500_000), Some(30)));

        let goes_on = StartRun {
            conversation_id: Some(uuid::Uuid::nil()),
            ..StartRun::default()
        };
        assert_eq!(with(goes_on, &usual(), true).accept_all, None);

        let none = with(StartRun::default(), &Preferences::default(), true);
        assert!(!none.research && !none.self_check && none.thinking.is_none());
        assert_eq!((none.budget_micros, none.time_limit_min), (None, None));
    }

    #[test]
    fn what_was_said_for_it_goes_first_and_the_role_still_holds() {
        let said = StartRun {
            thinking: Some(Thinking::Quick),
            budget_micros: Some(1),
            ..StartRun::default()
        };
        let run = with(said, &usual(), false);
        assert!(!run.research);
        assert_eq!(
            (run.thinking, run.budget_micros),
            (Some(Thinking::Quick), Some(1))
        );
    }

    #[test]
    fn a_quick_answer_leaves_out_what_takes_time() {
        let mut usual = usual();
        let asked = StartRun {
            fast: true,
            ..StartRun::default()
        };
        let run = with(asked, &usual, true);
        assert!(run.fast && !run.research && !run.self_check && run.thinking.is_none());
        assert_eq!(run.accept_all, Some(true));

        usual.usual_fast = true;
        assert!(with(StartRun::default(), &usual, true).fast);
        // What they ask for this time goes first.
        let deep = StartRun {
            research: true,
            ..StartRun::default()
        };
        assert!(!with(deep, &usual, true).fast);
    }

    #[test]
    fn nobody_decides_for_a_group_of_a_shared_space() {
        let id = uuid::Uuid::nil();
        let input = StartRun {
            space: Some(crate::group_space::InSpace { space: id, place: id }),
            ..StartRun::default()
        };
        let run = with(input, &usual(), true);
        assert!(!run.research && !run.self_check && run.thinking.is_none() && run.accept_all.is_none());
    }
}
