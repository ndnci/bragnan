//! Waiting for a place in the sandbox, in short turns: whoever asked is told that it waits, for what, and when
//! it has its place (ADR-0142).

use std::future::Future;
use std::pin::pin;
use std::time::Duration;

use bragnan_core::blocks::Blocked;
use bragnan_core::error::{Error, ErrorKind};
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{Instant, sleep, timeout};

/// How long the controller keeps each turn waiting.
pub const PATIENCE: Duration = Duration::from_secs(2);
/// How long for all the turns: past that, what is full is said, with what can be done.
const LONGEST: Duration = Duration::from_secs(30);
/// Between two turns, for a controller that would refuse at once.
const PAUSE: Duration = Duration::from_millis(500);

tokio::task_local! {
    static TOLD: UnboundedSender<Option<Blocked>>;
}

/// Runs `work`; `told` receives what it waits for, then `None` once it has its place.
pub async fn listened<F: Future>(told: UnboundedSender<Option<Blocked>>, work: F) -> F::Output {
    TOLD.scope(told, work).await
}

fn tell(what: Option<Blocked>) {
    // Nobody listens outside of a request, or any more.
    let _ = TOLD.try_with(|t| t.send(what));
}

/// Asks until there is a place, [`LONGEST`] at most.
pub(crate) async fn for_a_place<T, F>(ask: impl Fn() -> F) -> Result<T, Error>
where
    F: Future<Output = Result<T, Error>>,
{
    let since = Instant::now();
    let mut waits = false;
    loop {
        let mut turn = pin!(ask());
        let answer = if waits {
            // Not refused after its turn: it has its place, and works.
            if let Ok(answer) = timeout(PATIENCE * 2, &mut turn).await {
                answer
            } else {
                waits = false;
                tell(None);
                turn.await
            }
        } else {
            turn.await
        };
        match answer {
            // Only a place that is taken: a sandbox that does not answer is not asked again.
            Err(e)
                if e.kind == ErrorKind::RateLimited && e.blocked.is_some() && since.elapsed() < LONGEST =>
            {
                waits = true;
                tell(e.blocked.map(|b| *b));
                sleep(PAUSE).await;
            }
            answer => {
                if waits {
                    tell(None);
                }
                return answer;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_core::blocks::Kind;
    use std::cell::Cell;
    use tokio::sync::mpsc::unbounded_channel;

    fn full() -> Error {
        Error::new(ErrorKind::RateLimited, "busy").blocked(Blocked::new(Kind::SandboxPrograms).at(2, 2))
    }

    #[tokio::test(start_paused = true)]
    async fn it_says_that_it_waits_then_that_it_works() {
        let (told, mut heard) = unbounded_channel();
        let turns = Cell::new(0);
        let done = listened(
            told,
            for_a_place(|| async {
                turns.set(turns.get() + 1);
                sleep(PATIENCE).await;
                if turns.get() < 3 {
                    return Err(full());
                }
                sleep(Duration::from_secs(40)).await;
                Ok("done")
            }),
        )
        .await;
        assert_eq!((done.unwrap(), turns.get()), ("done", 3));
        assert_eq!(heard.recv().await.flatten().unwrap().limit, Some(2));
        assert!(heard.recv().await.flatten().is_some());
        assert_eq!(heard.recv().await, Some(None));
        assert_eq!(heard.recv().await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn it_gives_up_and_other_refusals_are_not_tried_again() {
        let turns = Cell::new(0_u32);
        let ask = |e: fn() -> Error| {
            let turns = &turns;
            for_a_place(move || async move {
                turns.set(turns.get() + 1);
                Err::<(), _>(e())
            })
        };
        let start = Instant::now();
        assert!(ask(full).await.unwrap_err().blocked.is_some());
        assert!(start.elapsed() < LONGEST * 2 && turns.get() <= 61);
        turns.set(0);
        // Another kit is being installed: it says nothing of a place.
        assert!(ask(|| Error::new(ErrorKind::RateLimited, "busy")).await.is_err());
        assert_eq!(turns.get(), 1);
    }
}
