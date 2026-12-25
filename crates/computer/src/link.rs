//! The connection of this computer to its instance: it is always this computer that opens it, and nothing
//! listens here. It says what is allowed, receives its orders on a stream of events, and answers them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use bragnan_paired::http::Client;
use bragnan_paired::pair;
use bragnan_paired::store::{Session, Store};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::follow::{Computer, Person};
use crate::order::{Known, Signed};
use crate::rights::Rights;

/// The rights and the pause are looked at this often: another program of this computer may have changed them.
const LOOKS: Duration = Duration::from_secs(2);
/// The orders that may wait here while one is followed. The instance gives them one at a time: more is not its
/// usual behaviour, and the connection is opened again.
const AHEAD: usize = 2;
/// An answer that does not arrive is sent again this many times: after that, nobody waits for it.
const TRIES: u32 = 5;
/// What changed here is said again this many times: about an hour in all.
const TELLS: u32 = 10;

/// Connects this computer through a program of it that is signed in already. The session it gets reaches its
/// orders and nothing else.
pub async fn connect(person: &mut Client, store: &Store, name: &str) -> Result<()> {
    let got = person.post("/api/v1/computers", &json!({ "name": name })).await?;
    let part = |field: &str| {
        got[field]
            .as_str()
            .map(str::to_owned)
            .context("the server's answer cannot be read")
    };
    let session = person.session();
    store.save(&Session {
        url: session.url.clone(),
        instance_id: session.instance_id.clone(),
        fingerprint: session.fingerprint.clone(),
        id: Some(part("id")?),
        token: part("token")?,
        expires_at: part("expires_at")?,
        refresh_token: part("refresh_token")?,
    })
}

/// The key this computer obeys: the one it was paired with, proven again by the server that answers now.
pub async fn known(store: &Store) -> Result<Known> {
    let session = store.load()?;
    let computer: Uuid = session
        .id
        .as_deref()
        .and_then(|id| id.parse().ok())
        .context("this computer does not know its own name: connect it again")?;
    let http = bragnan_paired::http::plain_client(store.program())?;
    let who = pair::inspect(&http, &session.url, Some(&session.fingerprint)).await?;
    Ok(Known {
        key: who.key()?,
        computer,
    })
}

/// Tells the instance that this computer goes, and forgets its session.
pub async fn disconnect(store: &Store) -> Result<()> {
    let mut client = Client::open(store.clone())?;
    let told = client.delete("/api/v1/computer").await;
    // Closed there already: that is what was wanted.
    if !client.gone() {
        told?;
    }
    store.forget()
}

/// What this computer says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Says {
    rights: Rights,
    paused: bool,
}

struct Tells {
    client: Client,
    version: &'static str,
    last: Option<Says>,
    /// What did not arrive, how many times, and when it is said again.
    late: Option<(Says, u32, Instant)>,
}

impl Tells {
    /// Only when something changed. What does not arrive is said again, less and less often, then not any
    /// more until something changes: the stream of orders says by itself when the instance is gone.
    async fn tell_changes(&mut self, says: Says) {
        let tries = match &self.late {
            Some((late, tries, next)) if *late == says => {
                if *tries >= TELLS || Instant::now() < *next {
                    return;
                }
                *tries
            }
            _ => 0,
        };
        self.late = match self.tell(says.clone()).await {
            Ok(()) => None,
            Err(_) => Some((says, tries + 1, Instant::now() + LOOKS * 2_u32.pow(tries + 1))),
        };
    }

    async fn tell(&mut self, says: Says) -> Result<()> {
        if self.last.as_ref() == Some(&says) {
            return Ok(());
        }
        let body = json!({
            "system": std::env::consts::OS,
            "version": self.version,
            "rights": says.rights,
            "paused": says.paused,
            // Said once, before the first order is received.
            "starts": self.last.is_none(),
        });
        self.client.put("/api/v1/computer", &body).await?;
        self.last = Some(says);
        Ok(())
    }
}

/// What cannot be read allows nothing.
fn says<P: Person>(computer: &Computer<P>) -> Says {
    Says {
        rights: computer.rights().unwrap_or_default(),
        paused: computer.paused(),
    }
}

/// Why this computer does not follow orders any more.
#[derive(Debug, thiserror::Error)]
pub enum Ended {
    /// The instance closed the session of this computer.
    #[error("{0:#}")]
    Closed(anyhow::Error),
    /// Two programs with the same session would take the orders of each other.
    #[error("Bragnan is already connected here by another program of this computer")]
    Busy,
    #[error("{0:#}")]
    Other(#[from] anyhow::Error),
}

/// Follows the orders of the instance until it closes the session of this computer, and says why it ended.
/// A server that does not answer is waited for: one light request, less and less often, and nothing is
/// started meanwhile.
pub async fn serve<P: Person + 'static>(
    store: &Store,
    computer: Arc<Computer<P>>,
    version: &'static str,
) -> Ended {
    match follow(store, &computer, version).await {
        Ok(never) => match never {},
        Err(why) => {
            // Nobody will read what is being done now, nor what was received and not begun.
            computer.close();
            why
        }
    }
}

async fn follow<P: Person + 'static>(
    store: &Store,
    computer: &Arc<Computer<P>>,
    version: &'static str,
) -> Result<std::convert::Infallible, Ended> {
    computer.open_again();
    let alone =
        std::fs::File::create(store.beside("serving")).context("the folder of Bragnan cannot be written")?;
    if alone.try_lock().is_err() {
        return Err(Ended::Busy);
    }
    // One for each thing that is done at the same time; the lock of the store keeps their tokens together.
    let (mut listens, answers) = (Client::open(store.clone())?, Client::open(store.clone())?);
    let mut tells = Tells {
        client: Client::open(store.clone())?,
        version,
        last: None,
        late: None,
    };
    let mut pause = Duration::from_secs(1);
    while let Err(why) = tells.tell(says(computer)).await {
        if tells.client.gone() {
            return Err(Ended::Closed(why));
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(60));
    }

    let (given, orders) = mpsc::channel(AHEAD);
    let works = tokio::spawn(work(computer.clone(), answers, orders));
    let hears = async {
        let (mut after, mut pause) = (None, Duration::from_secs(1));
        loop {
            let mut too_many = false;
            let ended = listens
                .follow("/api/v1/computer/orders", &mut after, |name, data| {
                    match name {
                        "order" => {
                            // One that cannot be read is answered too: the instance waits for it.
                            let signed = serde_json::from_value(data.clone()).unwrap_or(Signed {
                                document: String::new(),
                                signature: String::new(),
                                number: data["number"].as_u64().unwrap_or_default(),
                            });
                            too_many = given.try_send(signed).is_err();
                        }
                        "let_go" => {
                            if let Some(number) = data["number"].as_u64() {
                                computer.let_go(number);
                            }
                        }
                        _ => {}
                    }
                    too_many
                })
                .await;
            if let (true, Err(why)) = (listens.gone(), ended) {
                break Ended::Closed(why);
            }
            // A server that restarts, that is asked too often, or that gave too many orders at once: it is asked
            // again, less and less often.
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(60));
        }
    };
    let watches = async {
        loop {
            tokio::time::sleep(LOOKS).await;
            tells.tell_changes(says(computer)).await;
        }
    };
    let ended = tokio::select! {
        why = hears => why,
        never = watches => never,
    };
    drop(given);
    // What it does now is let go by the caller, then it ends by itself: there is nothing more to receive.
    drop(works);
    Err(ended)
}

/// One order after the other, in the order they came.
async fn work<P: Person>(computer: Arc<Computer<P>>, mut client: Client, mut orders: mpsc::Receiver<Signed>) {
    while let Some(signed) = orders.recv().await {
        let answer = computer.follow(&signed).await;
        let Ok(body) = serde_json::to_value(&answer) else {
            continue;
        };
        send(&mut client, &body).await;
    }
}

async fn send(client: &mut Client, body: &Value) {
    let mut pause = Duration::from_secs(1);
    for _ in 0..TRIES {
        match client.post("/api/v1/computer/answers", body).await {
            Ok(_) => return,
            Err(_) if client.gone() => return,
            Err(_) => tokio::time::sleep(pause).await,
        }
        pause *= 2;
    }
}
