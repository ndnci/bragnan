#![allow(clippy::unwrap_used)]
//! A worker that does not hold a chat app's connection leaves its messages in the outbox; the one
//! that holds it sends them, in order (ADR-0104).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bragnan_channels::channel::{Channel, ChatChannel, Fut};
use bragnan_channels::{Clients, Outgoing, outbox};
use bragnan_core::error::Error;
use bragnan_db::{sqlx, testing::fresh_db};

/// An app on a held connection, as IRC is: what it sends is kept.
#[derive(Default)]
struct Held {
    holding: AtomicBool,
    sent: Mutex<Vec<(String, String)>>,
}

impl ChatChannel for Held {
    fn channel(&self) -> Channel {
        Channel::IRC
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push((to.to_owned(), out.text.clone()));
            Ok(String::new())
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    fn held(&self) -> bool {
        true
    }

    fn holding(&self) -> bool {
        self.holding.load(Ordering::Acquire)
    }
}

#[tokio::test]
async fn messages_wait_for_the_worker_that_holds_the_connection() {
    let db = fresh_db().await;
    let app = Arc::new(Held::default());
    let clients = Clients::new(vec![app.clone()]).with_db(db.clone());

    // Another worker holds the connection: the messages wait.
    clients
        .reply(Channel::IRC, "ada", &Outgoing::text("first"))
        .await
        .unwrap();
    clients
        .reply(
            Channel::IRC,
            "ada",
            &Outgoing::markdown("**second**").headed("Trip"),
        )
        .await
        .unwrap();
    assert!(app.sent.lock().unwrap().is_empty());
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_sends WHERE channel = 'irc'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(waiting, 2);

    // This one holds it: it sends them in order, and they are gone.
    app.holding.store(true, Ordering::Release);
    assert_eq!(outbox::drain(&db, app.as_ref()).await.unwrap(), 2);
    assert_eq!(
        *app.sent.lock().unwrap(),
        vec![
            ("ada".to_owned(), "first".to_owned()),
            ("ada".to_owned(), "**second**".to_owned())
        ]
    );
    assert_eq!(outbox::drain(&db, app.as_ref()).await.unwrap(), 0);

    // Holding it, a message goes at once.
    clients
        .reply(Channel::IRC, "ada", &Outgoing::text("third"))
        .await
        .unwrap();
    assert_eq!(app.sent.lock().unwrap().len(), 3);

    // Without the database, nothing can wait: the sender is told.
    app.holding.store(false, Ordering::Release);
    let alone = Clients::new(vec![app.clone()]);
    assert!(
        alone
            .reply(Channel::IRC, "ada", &Outgoing::text("x"))
            .await
            .is_err()
    );
}
