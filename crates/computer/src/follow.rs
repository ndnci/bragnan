//! Follows the orders of the instance, one at a time, and keeps what was done.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use time::OffsetDateTime;
use tokio::sync::watch;

use crate::answer::{Answer, Done, Failed, NotDone, Outcome};
use crate::journal::Journal;
use crate::numbers::Numbers;
use crate::order::{Known, Order, Signed, What};
use crate::rights::{Decision, Rights};
use crate::{create, files, run, write_whole};

/// How long a question of this computer stays on the screen. Without an answer, it is no.
pub const QUESTION: Duration = Duration::from_secs(300);

/// The person at this computer, as the program that shows things reaches them.
pub trait Person: Send + Sync {
    /// Asks on this computer. No answer is no.
    fn accepts(&self, order: &Order) -> impl Future<Output = bool> + Send;
    /// Something is being done now, or nothing is any more.
    fn sees(&self, what: Option<&What>);
}

pub struct Computer<P> {
    folder: PathBuf,
    known: Known,
    numbers: Numbers,
    journal: Journal,
    person: P,
    stopped: watch::Sender<bool>,
    /// The pause is on the disk: another program of this computer may end it.
    kept: AtomicBool,
    /// The orders the app does not want any more, while they are here.
    let_go: watch::Sender<BTreeSet<u64>>,
    /// The order that is here now.
    current: AtomicU64,
    /// One order at a time: what the person sees is what is done.
    turn: tokio::sync::Mutex<()>,
}

impl<P: Person> Computer<P> {
    /// `folder` holds the rights, the journal and the number of the last order.
    pub fn open(folder: &Path, known: Known, person: P) -> Result<Self> {
        never_as_administrator()?;
        create(folder)?;
        let paused = paused(folder);
        Ok(Self {
            folder: folder.to_owned(),
            known,
            numbers: Numbers::new(folder),
            journal: Journal::new(folder),
            person,
            stopped: watch::Sender::new(paused),
            kept: AtomicBool::new(paused),
            let_go: watch::Sender::default(),
            current: AtomicU64::default(),
            turn: tokio::sync::Mutex::default(),
        })
    }

    /// Stops what runs now, and refuses everything until the person starts again on this computer.
    pub fn stop(&self) -> Result<()> {
        // First what runs: a full disk must not keep it going.
        self.stopped.send_replace(true);
        self.write(0, "stop", "done");
        pause(&self.folder)?;
        self.kept.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn start_again(&self) -> Result<()> {
        unpause(&self.folder)?;
        self.write(0, "start again", "done");
        self.stopped.send_replace(false);
        Ok(())
    }

    /// The request an order comes from was stopped in the app: what runs for it ends, and nothing else.
    pub fn let_go(&self, number: u64) {
        self.let_go.send_modify(|gone| {
            gone.insert(number);
        });
    }

    /// The instance does not know this computer any more.
    pub fn let_go_current(&self) {
        self.let_go(self.current.load(Ordering::SeqCst));
    }

    /// Ends when the person stops everything, or the app does not want this order any more.
    async fn interrupted(&self, number: u64) -> Outcome {
        let (mut stopped, mut let_go) = (self.stopped.subscribe(), self.let_go.subscribe());
        tokio::select! {
            _ = stopped.wait_for(|s| *s) => Outcome::Paused,
            _ = let_go.wait_for(|gone| gone.contains(&number)) => Outcome::LetGo,
        }
    }

    pub fn rights(&self) -> Result<Rights> {
        Rights::load(&self.folder)
    }

    /// Also what another program of this computer decided: a pause stops what runs here.
    pub fn paused(&self) -> bool {
        let there = paused(&self.folder);
        if there {
            self.kept.store(true, Ordering::SeqCst);
        } else if !self.kept.load(Ordering::SeqCst) {
            // One that could not be written holds here.
            return *self.stopped.borrow();
        }
        self.stopped.send_if_modified(|stopped| std::mem::replace(stopped, there) != there);
        there
    }

    /// Follows an order, or says why not.
    pub async fn follow(&self, signed: &Signed) -> Answer {
        let _turn = self.turn.lock().await;
        let order = match self.known.read(signed, OffsetDateTime::now_utc()) {
            Ok(order) => order,
            Err(why) => {
                let outcome = Outcome::Invalid { why };
                self.write(0, "an order", &outcome.word());
                return Answer {
                    number: None,
                    outcome,
                };
            }
        };
        self.current.store(order.number, Ordering::SeqCst);
        let outcome = self.decide(&order).await;
        self.let_go.send_modify(|gone| gone.retain(|n| *n > order.number));
        self.write(order.number, &order.what.line(), &outcome.word());
        Answer {
            number: Some(order.number),
            outcome,
        }
    }

    async fn decide(&self, order: &Order) -> Outcome {
        match self.numbers.take(order.number) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => return Outcome::Invalid { why },
            Err(_) => return Outcome::Trouble,
        }
        if self.paused() {
            return Outcome::Paused;
        }
        if self.let_go.borrow().contains(&order.number) {
            return Outcome::LetGo;
        }
        let Ok(rights) = Rights::load(&self.folder) else {
            return Outcome::NotAllowed;
        };
        match rights.decide(order) {
            Decision::Go => {}
            Decision::Refused => return Outcome::NotAllowed,
            Decision::Unapproved => return Outcome::Unapproved,
            Decision::AskHere => {
                let yes = tokio::select! {
                    yes = tokio::time::timeout(QUESTION, self.person.accepts(order)) => yes.unwrap_or(false),
                    why = self.interrupted(order.number) => return why,
                };
                if !yes {
                    return Outcome::Declined;
                }
            }
        }
        // The rights are read again: the person may have taken one back while the question was there.
        let Ok(rights) = Rights::load(&self.folder) else {
            return Outcome::NotAllowed;
        };
        if rights.decide(order) == Decision::Refused {
            return Outcome::NotAllowed;
        }
        // Written before it is done: a program that ends everything leaves its line.
        if self
            .journal
            .add(order.number, &order.what.line(), "begins")
            .is_err()
        {
            return Outcome::Trouble;
        }
        self.person.sees(Some(&order.what));
        let done = self.act(rights, order).await;
        self.person.sees(None);
        match done {
            Ok(result) => Outcome::Done { result },
            Err(why) => Outcome::Failed { why },
        }
    }

    async fn act(&self, rights: Rights, order: &Order) -> Result<Done, Failed> {
        if let What::Run {
            program,
            args,
            folder,
        } = &order.what
        {
            let stopped = self.interrupted(order.number);
            return run::run(&rights, program, args, folder, run::TIME, stopped)
                .await
                .map(Done::Output);
        }
        let what = order.what.clone();
        // Disks wait: this is not done on a thread that serves everything else.
        tokio::task::spawn_blocking(move || match what {
            What::Rights {} => Ok(Done::Rights { rights }),
            What::List { path } => files::list(&rights, &path).map(Done::Entries),
            What::Find { path, words } => files::find(&rights, &path, &words).map(Done::Entries),
            What::Read { path } => files::read(&rights, &path).map(|content| Done::File { content }),
            What::Write {
                path,
                content,
                replace,
            } => files::write(&rights, &path, &content, replace).map(|()| Done::Nothing),
            What::MakeFolder { path } => files::make_folder(&rights, &path).map(|()| Done::Nothing),
            What::Move { moves } => Ok(several(
                moves
                    .iter()
                    .map(|m| (&m.from, files::move_to(&rights, &m.from, &m.to))),
            )),
            What::Delete { paths } => Ok(several(paths.iter().map(|p| (p, files::delete(&rights, p))))),
            What::Run { .. } => Err(Failed::NotAllowed),
        })
        .await
        .unwrap_or_else(|e| Err(Failed::System { said: e.to_string() }))
    }

    fn write(&self, number: u64, what: &str, outcome: &str) {
        self.journal.add(number, what, outcome).ok();
    }
}

/// One after the other: what did not work is said, and the rest is done.
fn several<'a>(each: impl Iterator<Item = (&'a PathBuf, Result<(), Failed>)>) -> Done {
    let (mut done, mut not_done) = (0, Vec::new());
    for (path, outcome) in each {
        match outcome {
            Ok(()) => done += 1,
            Err(why) => not_done.push(NotDone {
                path: path.clone(),
                why,
            }),
        }
    }
    Done::Several { done, not_done }
}

/// Pauses the access for every program of this computer that uses `folder`.
pub fn pause(folder: &Path) -> Result<()> {
    write_whole(&folder.join("paused"), b"")
}

pub fn unpause(folder: &Path) -> Result<()> {
    match fs::remove_file(folder.join("paused")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub fn paused(folder: &Path) -> bool {
    // What cannot be known counts as paused.
    folder.join("paused").try_exists().unwrap_or(true)
}

/// Refuses to begin with the rights of an administrator: what Bragnan does is never more than what the
/// person does every day.
pub fn never_as_administrator() -> Result<()> {
    #[cfg(unix)]
    let administrator = rustix::process::geteuid().is_root();
    #[cfg(windows)]
    let administrator = std::process::Command::new("whoami")
        .arg("/groups")
        .output()
        .map_or(true, |o| {
            String::from_utf8_lossy(&o.stdout).contains("S-1-16-12288")
        });
    if administrator {
        bail!("start this program as yourself, not as an administrator");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use aws_lc_rs::signature::Ed25519KeyPair;

    use super::*;
    use crate::order::{Invalid, Move};
    use crate::order::tests::{key, known, order, sign};
    use crate::rights::Ask;

    use crate::tests::folder;

    /// A person who always gives the same answer, and counts the questions.
    #[derive(Clone)]
    struct Says(bool, Arc<AtomicUsize>);

    impl Person for Says {
        async fn accepts(&self, _: &Order) -> bool {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0
        }
        fn sees(&self, _: Option<&What>) {}
    }

    struct Lab {
        root: PathBuf,
        key: Ed25519KeyPair,
        computer: Computer<Says>,
        asked: Arc<AtomicUsize>,
        next: u64,
    }

    impl Lab {
        /// `<root>/files` is allowed, to read and write.
        fn new(what: &str, ask: Ask, says: bool) -> Self {
            let root = folder(what).canonicalize().unwrap();
            fs::create_dir(root.join("files")).unwrap();
            fs::write(root.join("files/a.txt"), "hello").unwrap();
            let mut rights = Rights::default();
            rights.allow_folder(&root.join("files"), true, ask).unwrap();
            rights.save(&root.join("own")).unwrap();
            let (key, asked) = (key(), Arc::new(AtomicUsize::new(0)));
            let person = Says(says, asked.clone());
            let computer = Computer::open(&root.join("own"), known(&key), person).unwrap();
            Self {
                root,
                key,
                computer,
                asked,
                next: 1,
            }
        }

        fn signed(&mut self, what: What, change: impl FnOnce(&mut Order)) -> Signed {
            let mut order = order(what);
            order.number = self.next;
            self.next += 1;
            change(&mut order);
            sign(&self.key, serde_json::to_string(&order).unwrap())
        }

        async fn gives(&mut self, what: What, change: impl FnOnce(&mut Order)) -> Outcome {
            let signed = self.signed(what, change);
            self.computer.follow(&signed).await.outcome
        }

        fn read(&self) -> What {
            What::Read {
                path: self.root.join("files/a.txt"),
            }
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).ok();
        }
    }

    #[tokio::test]
    async fn an_order_is_followed_once() {
        let mut lab = Lab::new("once", Ask::Never, false);
        let signed = lab.signed(lab.read(), |_| {});
        let first = lab.computer.follow(&signed).await;
        assert_eq!(first.number, Some(1));
        assert!(
            matches!(
                first.outcome,
                Outcome::Done {
                    result: Done::File { .. }
                }
            ),
            "{first:?}"
        );
        let again = lab.computer.follow(&signed).await;
        assert_eq!(again.outcome, Outcome::Invalid { why: Invalid::Again });
        // Nor by the program that starts after this one.
        let other = Computer::open(
            &lab.root.join("own"),
            known(&lab.key),
            lab.computer.person.clone(),
        )
        .unwrap();
        assert_eq!(
            other.follow(&signed).await.outcome,
            Outcome::Invalid { why: Invalid::Again }
        );
    }

    #[tokio::test]
    async fn this_computer_asks_whatever_the_app_says() {
        for (says, done) in [(true, true), (false, false)] {
            let mut lab = Lab::new("asks", Ask::Here, says);
            let outcome = lab.gives(lab.read(), |o| o.approved = true).await;
            assert_eq!(matches!(outcome, Outcome::Done { .. }), done, "{outcome:?}");
            assert_eq!(lab.asked.load(Ordering::Relaxed), 1);
        }
    }

    #[tokio::test]
    async fn outside_content_needs_an_approval_each_time() {
        let mut lab = Lab::new("outside", Ask::Never, true);
        let folder = What::MakeFolder {
            path: lab.root.join("files/new"),
        };
        assert_eq!(
            lab.gives(folder.clone(), |o| o.outside = true).await,
            Outcome::Unapproved
        );
        let approved = |o: &mut Order| (o.outside, o.approved) = (true, true);
        assert!(matches!(
            lab.gives(folder, approved).await,
            Outcome::Done { .. }
        ));
    }

    #[tokio::test]
    async fn several_files_are_one_question_and_each_is_told() {
        let mut lab = Lab::new("several", Ask::Here, true);
        let (files, asked) = (lab.root.join("files"), lab.asked.clone());
        fs::write(files.join("b.txt"), "b").unwrap();
        let to = |from: &str, to: &str| Move {
            from: files.join(from),
            to: files.join(to),
        };
        let moves = vec![to("a.txt", "1.txt"), to("none.txt", "2.txt"), to("b.txt", "3.txt")];
        let outcome = lab.gives(What::Move { moves }, |_| {}).await;
        let Outcome::Done {
            result: Done::Several { done, not_done },
        } = outcome
        else {
            panic!("{outcome:?}")
        };
        assert_eq!((done, not_done.len()), (2, 1));
        assert_eq!(not_done[0].why, Failed::Missing);
        assert!(files.join("3.txt").exists());
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn an_order_the_app_let_go_is_not_followed() {
        let mut lab = Lab::new("let-go", Ask::Never, true);
        lab.computer.let_go(1);
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::LetGo);
        assert!(
            matches!(lab.gives(lab.read(), |_| {}).await, Outcome::Done { .. }),
            "the next one is"
        );
    }

    #[tokio::test]
    async fn the_instance_widens_nothing() {
        let mut lab = Lab::new("widen", Ask::Never, true);
        let outside = What::Read {
            path: lab.root.join("own/rights.json"),
        };
        let all = |o: &mut Order| o.approved = true;
        assert_eq!(lab.gives(outside, all).await, Outcome::NotAllowed);
        let run = What::Run {
            program: "/bin/sh".into(),
            args: vec![],
            folder: lab.root.join("files"),
        };
        assert_eq!(lab.gives(run, all).await, Outcome::NotAllowed);
        assert_eq!(
            lab.asked.load(Ordering::Relaxed),
            0,
            "what is not allowed is not even asked"
        );
    }

    #[tokio::test]
    async fn a_right_taken_back_counts_at_once() {
        let mut lab = Lab::new("back", Ask::Never, true);
        assert!(matches!(
            lab.gives(lab.read(), |_| {}).await,
            Outcome::Done { .. }
        ));
        Rights::default().save(&lab.root.join("own")).unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::NotAllowed);
        fs::write(lab.root.join("own/rights.json"), "{").unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::NotAllowed);
    }

    #[tokio::test]
    async fn a_pause_holds_until_the_person_starts_again() {
        let mut lab = Lab::new("pause", Ask::Never, true);
        lab.computer.stop().unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::Paused);
        let other = Computer::open(
            &lab.root.join("own"),
            known(&lab.key),
            lab.computer.person.clone(),
        )
        .unwrap();
        assert!(other.paused(), "a restart does not end the pause");
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::Paused);
        // By another program of this computer.
        other.start_again().unwrap();
        assert!(matches!(
            lab.gives(lab.read(), |_| {}).await,
            Outcome::Done { .. }
        ));
    }

    #[tokio::test]
    async fn the_journal_has_each_order_and_no_content() {
        let mut lab = Lab::new("told", Ask::Never, true);
        let path = lab.root.join("files/secret-plan.txt");
        let write = What::Write {
            path,
            content: "aGVsbG8gdGhlcmU=".to_owned(),
            replace: false,
        };
        assert!(matches!(lab.gives(write, |_| {}).await, Outcome::Done { .. }));
        let bad = sign(&key(), "{}".to_owned());
        assert_eq!(lab.computer.follow(&bad).await.number, None);
        let told = crate::journal::read(&lab.root.join("own")).unwrap();
        let words: Vec<&str> = told.lines.iter().map(|l| l.outcome.as_str()).collect();
        assert_eq!(words[..2], ["begins", "done"]);
        assert!(words[2].starts_with("refused"), "{words:?}");
        assert_eq!(told.broken, None);
        assert!(!told.lines.iter().any(|l| l.what.contains("aGVsbG8")));
    }
}
