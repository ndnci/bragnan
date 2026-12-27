// The text of a test, encoded. cspell:ignore Ghlcm
//! Follows the orders of the instance, one at a time, and keeps what was done.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use time::OffsetDateTime;
use tokio::sync::watch;
use uuid::Uuid;

use crate::answer::{Answer, Done, Failed, NotDone, Outcome, Screen};
use crate::journal::Journal;
use crate::numbers::Numbers;
use crate::order::{Act, CODE_TIME, Known, Move, Order, PUT_BACK, STEPS, Signed, What};
use crate::reach::Reach;
use crate::rights::{Decision, HOLDS, Rights};
use crate::said::{Said, path as shown};
use crate::{agents, code, create, files, run, write_whole};

/// How long a question of this computer stays on the screen. Without an answer, it is no.
pub const QUESTION: Duration = Duration::from_secs(300);

/// The orders the app let go that are remembered: it lets go of the one that is here, seldom of others.
const LET_GO: usize = 64;

/// Refusals written one by one in the journal in this time; more of them are counted. An instance that asks
/// for what is not allowed, again and again, must not push out what was done.
const REFUSALS: (u32, Duration) = (30, Duration::from_secs(600));

#[derive(Debug, Default)]
struct Refusals {
    since: Option<Instant>,
    written: u32,
    counted: u32,
}

/// What the person accepted once for a request.
#[derive(Debug, Clone)]
struct Accepted {
    request: Uuid,
    what: What,
    since: Instant,
    /// Answered on this computer.
    here: bool,
}

/// The person at this computer, as the program that shows things reaches them.
pub trait Person: Send + Sync {
    /// Asks on this computer. No answer is no.
    fn accepts(&self, order: &Order) -> impl Future<Output = bool> + Send;
    /// Asks about one thing on the way of an order that was accepted: what a coding agent wants to do. No answer is no.
    fn allows(&self, _: Said, _outside: bool) -> impl Future<Output = bool> + Send {
        async { false }
    }
    /// Something is being done now, or nothing is any more.
    fn sees(&self, what: Option<&What>);
    /// Looks at the screen for a request. A program without a window of its own does not.
    fn look(&self, _: Uuid) -> impl Future<Output = Result<Screen, Failed>> + Send {
        async { Err(Failed::NoScreen) }
    }
    /// Uses the mouse or the keyboard on what this request saw last, then looks at what came of it.
    fn act(&self, _: Uuid, _: &Act) -> impl Future<Output = Result<Screen, Failed>> + Send {
        async { Err(Failed::NoScreen) }
    }
    /// The mouse and the keyboard may be used until then, for this request; `None` once that is over.
    fn lends(&self, _: Option<Instant>) {}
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
    /// What the person accepted that holds ([`What::holds`]).
    accepted: Mutex<Option<Accepted>>,
    /// The rights as they were when the mouse and the keyboard were lent, and what was chosen in the app since: with
    /// them, the file of the rights could be written in another program.
    chosen: Mutex<Option<Rights>>,
    /// The orders the app does not want any more, while they are here.
    let_go: watch::Sender<BTreeSet<u64>>,
    /// The order that is here now.
    current: AtomicU64,
    /// This computer was turned off or disconnected: orders that are here already are not followed.
    closed: watch::Sender<bool>,
    refusals: Mutex<Refusals>,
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
            accepted: Mutex::default(),
            chosen: Mutex::default(),
            let_go: watch::Sender::default(),
            current: AtomicU64::default(),
            closed: watch::Sender::new(false),
            refusals: Mutex::default(),
            turn: tokio::sync::Mutex::default(),
        })
    }

    /// Stops what runs now, and refuses everything until the person starts again on this computer.
    pub fn stop(&self) -> Result<()> {
        // First what runs: a full disk must not keep it going. Until the pause is on the disk, it holds here.
        self.kept.store(false, Ordering::SeqCst);
        self.stopped.send_replace(true);
        self.forget();
        self.write(0, "stop", "done");
        pause(&self.folder)?;
        self.kept.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn start_again(&self) -> Result<()> {
        unpause(&self.folder)?;
        self.write(0, "start again", "done");
        self.kept.store(false, Ordering::SeqCst);
        self.stopped.send_replace(false);
        Ok(())
    }

    /// The request an order comes from was stopped in the app: what runs for it ends, and nothing else.
    pub fn let_go(&self, number: u64) {
        self.let_go.send_modify(|gone| {
            gone.insert(number);
            if gone.len() > LET_GO {
                gone.pop_first();
            }
        });
    }

    /// The instance does not know this computer any more, or its person turned this off: what is done ends, and
    /// nothing that was received is followed.
    pub fn close(&self) {
        self.closed.send_replace(true);
        self.forget();
    }

    /// What was accepted is asked again.
    pub fn forget(&self) {
        let had = self.accepted().take();
        if had.is_some_and(|a| matches!(a.what, What::Act { .. })) {
            self.person.lends(None);
        }
    }

    /// The person takes the mouse and the keyboard back: what is being done with them ends, and more is asked again.
    pub fn take_back(&self) {
        let acts = self
            .accepted()
            .as_ref()
            .is_some_and(|a| matches!(a.what, What::Act { .. }));
        if acts {
            self.forget();
            self.let_go(self.current.load(Ordering::SeqCst));
        }
    }

    fn accepted(&self) -> std::sync::MutexGuard<'_, Option<Accepted>> {
        self.accepted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the rights say, unless the person accepted it already for this very request. What the app says never
    /// stands for an answer given here.
    fn says(&self, rights: &Rights, order: &Order) -> Decision {
        let decision = rights.decide(order);
        let held = self.holds(order)
            && (decision == Decision::Unapproved || self.accepted().as_ref().is_some_and(|a| a.here));
        match decision {
            Decision::AskHere | Decision::Unapproved if held => Decision::Go,
            decision => decision,
        }
    }

    /// Whether something the person accepted covers this order.
    fn holds(&self, order: &Order) -> bool {
        self.accepted().as_ref().is_some_and(|a| {
            a.what.covers(&order.what) && a.request == order.request && a.since.elapsed() < HOLDS
        })
    }

    pub(crate) fn open_again(&self) {
        self.closed.send_replace(false);
    }

    /// Ends when the person stops everything, or the app does not want this order any more.
    async fn interrupted(&self, number: u64) -> Outcome {
        let (mut stopped, mut let_go) = (self.stopped.subscribe(), self.let_go.subscribe());
        let mut closed = self.closed.subscribe();
        tokio::select! {
            _ = closed.wait_for(|c| *c) => Outcome::LetGo,
            _ = stopped.wait_for(|s| *s) => Outcome::Paused,
            _ = let_go.wait_for(|gone| gone.contains(&number)) => Outcome::LetGo,
        }
    }

    /// What the person allows. Once the mouse and the keyboard were lent, only what they choose in the app changes it: a
    /// file that something else wrote is put back.
    pub fn rights(&self) -> Result<Rights> {
        let there = Rights::load(&self.folder);
        let chosen = self.chosen.lock().unwrap_or_else(PoisonError::into_inner).clone();
        match chosen {
            Some(chosen) if there.as_ref().ok() != Some(&chosen) => {
                chosen.save(&self.folder)?;
                self.write(0, PUT_BACK, "done");
                Ok(chosen)
            }
            _ => there,
        }
    }

    /// The person chose other rights in the app.
    pub fn choose(&self, rights: &Rights) -> Result<()> {
        let mut chosen = self.chosen.lock().unwrap_or_else(PoisonError::into_inner);
        rights.save(&self.folder)?;
        if chosen.is_some() {
            *chosen = Some(rights.clone());
        }
        Ok(())
    }

    /// Also what another program of this computer decided: a pause stops what runs here.
    pub fn paused(&self) -> bool {
        let there = paused(&self.folder);
        if there {
            // What was accepted before a pause is asked again after it.
            self.forget();
            self.kept.store(true, Ordering::SeqCst);
        } else if !self.kept.load(Ordering::SeqCst) {
            // One that could not be written holds here.
            return *self.stopped.borrow();
        }
        self.stopped
            .send_if_modified(|stopped| std::mem::replace(stopped, there) != there);
        there
    }

    /// Follows an order, or says why not.
    pub async fn follow(&self, signed: &Signed) -> Answer {
        let _turn = self.turn.lock().await;
        let order = match self.known.read(signed, OffsetDateTime::now_utc()) {
            Ok(order) => order,
            Err(why) => {
                let outcome = Outcome::Invalid { why };
                self.refused(0, "an order", &outcome.word());
                return Answer {
                    number: signed.number,
                    outcome,
                };
            }
        };
        self.current.store(order.number, Ordering::SeqCst);
        let outcome = self.decide(&order).await;
        self.let_go.send_modify(|gone| gone.retain(|n| *n > order.number));
        match outcome {
            Outcome::Done { .. } | Outcome::Failed { .. } | Outcome::Declined => {
                self.write(order.number, &order.what.line(), &outcome.word());
            }
            _ => self.refused(order.number, &order.what.line(), &outcome.word()),
        }
        Answer {
            number: order.number,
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
        if *self.closed.borrow() || self.let_go.borrow().contains(&order.number) {
            return Outcome::LetGo;
        }
        let Ok(rights) = self.rights() else {
            return Outcome::NotAllowed;
        };
        let decision = self.says(&rights, order);
        if decision == Decision::AskHere
            && let Err(why) = Reach::new(rights.clone(), &self.folder).check_order(&order.what)
        {
            return Outcome::Failed { why };
        }
        match decision {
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
        if let What::Code { agent, folder, .. } = &order.what {
            match self.trusts(&rights, order, agent, folder).await {
                Ok(true) => {}
                Ok(false) => return Outcome::Declined,
                Err(why) => return *why,
            }
        }
        // The rights are read again: the person may have taken one back while the question was there.
        let Ok(rights) = self.rights() else {
            return Outcome::NotAllowed;
        };
        if rights.decide(order) == Decision::Refused {
            return Outcome::NotAllowed;
        }
        if self.paused() {
            return Outcome::Paused;
        }
        // It counts from the acceptance, never from the last look: it ends, however often Bragnan looks.
        let here = decision == Decision::AskHere;
        if order.what.holds() && (here || (order.approved && !self.holds(order))) {
            let since = Instant::now();
            // Of another request, or of less than this.
            self.forget();
            *self.accepted() = Some(Accepted {
                request: order.request,
                what: order.what.clone(),
                since,
                here,
            });
            if matches!(order.what, What::Act { .. }) {
                let mut chosen = self.chosen.lock().unwrap_or_else(PoisonError::into_inner);
                chosen.get_or_insert_with(|| rights.clone());
                self.person.lends(Some(since + HOLDS));
            }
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
        let done = self.act(Reach::new(rights, &self.folder), order).await;
        self.person.sees(None);
        match done {
            Ok(result) => Outcome::Done { result },
            Err(why) => Outcome::Failed { why },
        }
    }

    /// The settings a folder holds for coding agents can start commands by themselves. The person is told of them once, and
    /// again when they change: a project that comes from elsewhere is not one that they wrote.
    async fn trusts(
        &self,
        rights: &Rights,
        order: &Order,
        agent: &str,
        folder: &Path,
    ) -> Result<bool, Box<Outcome>> {
        let Some(top) = rights.folder_of(folder) else {
            return Err(Box::new(Outcome::NotAllowed));
        };
        let Some((files, mark)) = agents::settings_in(folder, &top.path) else {
            return Ok(true);
        };
        let kept = self.folder.join("trusted.json");
        // What cannot be read trusts nothing.
        let mut trusted: BTreeMap<PathBuf, String> = fs::read(&kept)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        if trusted.get(folder) == Some(&mark) {
            return Ok(true);
        }
        let question = Said {
            kind: "code_settings",
            agent: agents::known(agent).map(|a| a.name.to_owned()),
            starts_in: Some(shown(folder)),
            paths: files.iter().map(|f| shown(f)).collect(),
            ..Said::default()
        };
        let yes = tokio::select! {
            yes = tokio::time::timeout(QUESTION, self.person.allows(question, order.outside)) => yes.unwrap_or(false),
            why = self.interrupted(order.number) => return Err(Box::new(why)),
        };
        if yes {
            trusted.retain(|folder, _| folder.is_dir());
            trusted.insert(folder.to_owned(), mark);
            // One that is not kept is asked again.
            if let Ok(text) = serde_json::to_vec_pretty(&trusted) {
                write_whole(&kept, &text).ok();
            }
        }
        Ok(yes)
    }

    async fn act(&self, reach: Reach, order: &Order) -> Result<Done, Failed> {
        if let What::Code { agent, folder, task } = &order.what {
            let agent = reach.rights.agent(agent).ok_or(Failed::NotAllowed)?;
            let job = code::Job {
                agent,
                folder,
                task,
                commands: agent.commands && !order.outside,
                time: CODE_TIME,
            };
            let (person, outside) = (&self.person, order.outside);
            let asks = |said| async move {
                tokio::time::timeout(QUESTION, person.allows(said, outside))
                    .await
                    .ok()
            };
            let told = |line: &str, outcome: &str| {
                self.write(order.number, &format!("{STEPS}{line}"), outcome);
            };
            let stopped = self.interrupted(order.number);
            let worked = code::work(&reach, job, asks, told, stopped).await?;
            if !worked.changed.is_empty() {
                let some: Vec<String> = worked.changed.iter().take(50).map(|p| shown(p)).collect();
                let count = worked.changed.len();
                let files = if count == 1 { "file" } else { "files" };
                let line = format!("{STEPS}{count} {files}: {}", some.join(", "));
                self.write(order.number, &line, "done");
            }
            return Ok(Done::Worked(worked));
        }
        if let What::Run {
            program,
            args,
            folder,
        } = &order.what
        {
            let stopped = self.interrupted(order.number);
            return run::run(&reach, program, args, folder, run::TIME, stopped)
                .await
                .map(Done::Output);
        }
        if matches!(order.what, What::Look {}) {
            return tokio::select! {
                seen = self.person.look(order.request) => seen.map(Done::Screen),
                _ = self.interrupted(order.number) => Err(Failed::Stopped),
            };
        }
        if let What::Act { act } = &order.what {
            return tokio::select! {
                seen = self.person.act(order.request, act) => {
                    // They took the mouse: it is theirs again, until they are asked and say yes once more.
                    if matches!(seen, Err(Failed::Moved)) {
                        self.forget();
                    }
                    seen.map(Done::Screen)
                }
                _ = self.interrupted(order.number) => Err(Failed::Stopped),
            };
        }
        let what = order.what.clone();
        let stops = Arc::new(AtomicBool::new(false));
        let seen = stops.clone();
        // Disks wait: this is not done on a thread that serves everything else.
        let mut works = tokio::task::spawn_blocking(move || files_of(&reach, what, &seen));
        let done = tokio::select! {
            done = &mut works => done,
            _ = self.interrupted(order.number) => {
                // Between two files, never in the middle of one.
                stops.store(true, Ordering::Relaxed);
                works.await
            }
        };
        done.unwrap_or_else(|e| Err(Failed::System { said: e.to_string() }))
    }

    /// A refusal, or how many there were when they are too many to be written one by one.
    fn refused(&self, number: u64, what: &str, outcome: &str) {
        let (most, time) = REFUSALS;
        let counted = {
            let mut r = self.refusals.lock().unwrap_or_else(PoisonError::into_inner);
            let mut counted = 0;
            if r.since.is_none_or(|since| since.elapsed() > time) {
                counted = std::mem::take(&mut *r).counted;
                r.since = Some(Instant::now());
            }
            if r.written >= most {
                r.counted += 1;
                // Said once when it begins: what follows is only counted.
                if r.counted > 1 {
                    return;
                }
                drop(r);
                return self.write(0, "many orders", "refused: they are only counted from here");
            }
            r.written += 1;
            counted
        };
        if counted > 0 {
            self.write(0, &format!("{counted} more orders"), "refused");
        }
        self.write(number, what, outcome);
    }

    fn write(&self, number: u64, what: &str, outcome: &str) {
        self.journal.add(number, what, outcome).ok();
    }
}

/// What an order does with files.
fn files_of(reach: &Reach, what: What, stopped: &AtomicBool) -> Result<Done, Failed> {
    match what {
        What::Rights {} => Ok(Done::Rights {
            rights: reach.rights.clone(),
        }),
        What::List { path } => files::list(reach, &path).map(Done::Entries),
        What::Find { path, words } => files::find(reach, &path, &words, stopped).map(Done::Entries),
        What::Read { path } => files::read(reach, &path).map(|content| Done::File { content }),
        What::Write {
            path,
            content,
            replace,
        } => files::write(reach, &path, &content, replace).map(|()| Done::Nothing),
        What::MakeFolder { path } => files::make_folder(reach, &path).map(|()| Done::Nothing),
        What::Move { moves } => {
            let each = |m: &Move| files::move_to(reach, &m.from, &m.to);
            Ok(several(stopped, moves.iter().map(|m| (&m.from, m)), each))
        }
        What::Delete { paths } => {
            let each = |p: &PathBuf| files::delete(reach, p);
            Ok(several(stopped, paths.iter().map(|p| (p, p)), each))
        }
        What::Run { .. }
        | What::Code { .. }
        | What::Look {}
        | What::Act { .. }
        // Of a browser: no right of this computer covers them.
        | What::Tabs {}
        | What::Open { .. }
        | What::Page { .. }
        | What::Use { .. } => Err(Failed::NotAllowed),
    }
}

/// One after the other, until it is stopped: what did not work is said, and the rest is done.
fn several<'a, T>(
    stopped: &AtomicBool,
    all: impl Iterator<Item = (&'a PathBuf, T)>,
    each: impl Fn(T) -> Result<(), Failed>,
) -> Done {
    let (mut done, mut not_done) = (0, Vec::new());
    for (path, one) in all {
        let outcome = match stopped.load(Ordering::Relaxed) {
            true => Err(Failed::Stopped),
            false => each(one),
        };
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
            // High, and the system itself.
            let groups = String::from_utf8_lossy(&o.stdout).into_owned();
            ["S-1-16-12288", "S-1-16-16384"]
                .iter()
                .any(|level| groups.contains(level))
        });
    if administrator {
        bail!("start this program as yourself, not as an administrator");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use aws_lc_rs::signature::Ed25519KeyPair;

    use super::*;
    use crate::order::Invalid;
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
        async fn allows(&self, _: Said, _: bool) -> bool {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0
        }
        fn sees(&self, _: Option<&What>) {}
        async fn look(&self, _: Uuid) -> Result<Screen, Failed> {
            Ok(Screen::default())
        }
        async fn act(&self, _: Uuid, _: &Act) -> Result<Screen, Failed> {
            Ok(Screen::default())
        }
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
            rights.save(&root.join("bragnan/own")).unwrap();
            let (key, asked) = (key(), Arc::new(AtomicUsize::new(0)));
            let person = Says(says, asked.clone());
            let computer = Computer::open(&root.join("bragnan/own"), known(&key), person).unwrap();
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
        assert_eq!(first.number, 1);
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
            &lab.root.join("bragnan/own"),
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
    async fn nobody_is_asked_about_what_is_never_opened() {
        let mut lab = Lab::new("never", Ask::Here, true);
        let (files, asked) = (lab.root.join("files"), lab.asked.clone());
        fs::write(files.join(".env"), "KEY=1").unwrap();
        let read = |path: PathBuf| What::Read { path };
        let climbs = read(files.join("../files/a.txt"));
        assert_eq!(lab.gives(climbs, |_| {}).await, Outcome::NotAllowed);
        let kept = Outcome::Failed { why: Failed::Kept };
        assert_eq!(lab.gives(read(files.join(".env")), |_| {}).await, kept);
        let paths = vec![files.join(".env"), files.join(".ssh/id_rsa")];
        assert_eq!(lab.gives(What::Delete { paths }, |_| {}).await, kept);
        assert_eq!(asked.load(Ordering::Relaxed), 0);
        // One of them can: it is asked, and the other one is told.
        let to = |from: &str, to: &str| Move {
            from: files.join(from),
            to: files.join(to),
        };
        let moves = vec![to(".env", "env.txt"), to("a.txt", "b.txt")];
        let outcome = lab.gives(What::Move { moves }, |_| {}).await;
        assert!(
            matches!(&outcome, Outcome::Done { result: Done::Several { done: 1, not_done } } if not_done.len() == 1),
            "{outcome:?}"
        );
        assert_eq!(asked.load(Ordering::Relaxed), 1);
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
        assert!(matches!(lab.gives(folder, approved).await, Outcome::Done { .. }));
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
        let moves = vec![
            to("a.txt", "1.txt"),
            to("none.txt", "2.txt"),
            to("b.txt", "3.txt"),
        ];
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
    async fn a_look_is_accepted_once_for_its_request() {
        let mut lab = Lab::new("look", Ask::Here, true);
        let own = lab.root.join("bragnan/own");
        let asked = lab.asked.clone();
        let count = || asked.load(Ordering::Relaxed);
        assert_eq!(lab.gives(What::Look {}, |_| {}).await, Outcome::NotAllowed);
        let mut rights = Rights::load(&own).unwrap();
        rights.screen = Some(Ask::Here);
        rights.save(&own).unwrap();
        for _ in 0..3 {
            let seen = lab.gives(What::Look {}, |_| {}).await;
            assert!(matches!(seen, Outcome::Done { .. }), "{seen:?}");
        }
        assert_eq!(count(), 1);
        lab.gives(What::Look {}, |o| o.request = Uuid::from_u128(9)).await;
        assert_eq!(count(), 2, "another request asks");
        lab.gives(lab.read(), |o| o.request = Uuid::from_u128(9)).await;
        assert_eq!(count(), 3, "a file is another question");
        lab.computer.stop().unwrap();
        lab.computer.start_again().unwrap();
        lab.gives(What::Look {}, |o| o.request = Uuid::from_u128(9)).await;
        assert_eq!(count(), 4, "a stop ends what was accepted");

        // Approved in the app, then for the computer itself to ask: the app's word does not stand for it.
        rights.screen = Some(Ask::App);
        rights.save(&own).unwrap();
        let other = |o: &mut Order| o.request = Uuid::from_u128(5);
        assert_eq!(lab.gives(What::Look {}, other).await, Outcome::Unapproved);
        let approved = |o: &mut Order| (o.request, o.approved) = (Uuid::from_u128(5), true);
        assert!(matches!(
            lab.gives(What::Look {}, approved).await,
            Outcome::Done { .. }
        ));
        assert!(matches!(
            lab.gives(What::Look {}, other).await,
            Outcome::Done { .. }
        ));
        assert_eq!(count(), 4);
        rights.screen = Some(Ask::Here);
        rights.save(&own).unwrap();
        lab.gives(What::Look {}, other).await;
        assert_eq!(count(), 5);
    }

    #[tokio::test]
    async fn the_hands_are_accepted_apart_from_the_eyes() {
        let mut lab = Lab::new("act", Ask::Here, true);
        let own = lab.root.join("bragnan/own");
        let asked = lab.asked.clone();
        let count = || asked.load(Ordering::Relaxed);
        let mut rights = Rights::load(&own).unwrap();
        (rights.screen, rights.hands) = (Some(Ask::Here), Some(Ask::Here));
        rights.save(&own).unwrap();
        let press = || What::Act {
            act: Act::Press {
                item: 1,
                name: "Send".into(),
            },
        };
        lab.gives(What::Look {}, |_| {}).await;
        assert_eq!(count(), 1);
        for _ in 0..3 {
            let done = lab.gives(press(), |_| {}).await;
            assert!(matches!(done, Outcome::Done { .. }), "{done:?}");
        }
        assert_eq!(count(), 2, "seeing was not touching");
        lab.gives(What::Look {}, |_| {}).await;
        assert_eq!(count(), 2, "touching is seeing");
        // Taken back from the band on the screen: the next one asks.
        lab.computer.forget();
        lab.gives(press(), |_| {}).await;
        assert_eq!(count(), 3);
        // What the app says does not stand for the answer given here.
        lab.computer.forget();
        lab.gives(press(), |o| o.approved = true).await;
        assert_eq!(count(), 4);
        rights.screen = None;
        lab.computer.choose(&rights).unwrap();
        assert_eq!(lab.gives(press(), |_| {}).await, Outcome::NotAllowed);
    }

    /// The assistant that has the mouse and the keyboard could write the file of its own rights, in an editor.
    #[tokio::test]
    async fn once_the_hands_were_lent_only_the_app_changes_the_rights() {
        let mut lab = Lab::new("widened", Ask::Here, true);
        let own = lab.root.join("bragnan/own");
        let mut rights = Rights::load(&own).unwrap();
        (rights.screen, rights.hands) = (Some(Ask::Here), Some(Ask::Here));
        rights.save(&own).unwrap();
        let act = What::Act {
            act: Act::Type { text: "a".into() },
        };
        assert!(matches!(lab.gives(act, |_| {}).await, Outcome::Done { .. }));

        let mut wider = rights.clone();
        wider.folders[0].ask = Ask::Never;
        wider.save(&own).unwrap();
        let asked = lab.asked.load(Ordering::Relaxed);
        assert!(matches!(
            lab.gives(lab.read(), |_| {}).await,
            Outcome::Done { .. }
        ));
        assert_eq!(
            lab.asked.load(Ordering::Relaxed),
            asked + 1,
            "they are asked still"
        );
        assert_eq!(Rights::load(&own).unwrap(), rights);
        fs::remove_file(own.join("rights.json")).unwrap();
        assert_eq!(lab.computer.rights().unwrap(), rights);

        lab.computer.choose(&wider).unwrap();
        assert_eq!(lab.computer.rights().unwrap(), wider);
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
    async fn once_turned_off_nothing_that_was_received_is_followed() {
        let mut lab = Lab::new("closed", Ask::Never, true);
        lab.computer.close();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::LetGo);
        lab.computer.open_again();
        assert!(matches!(
            lab.gives(lab.read(), |_| {}).await,
            Outcome::Done { .. }
        ));
    }

    #[tokio::test]
    async fn a_second_stop_holds_without_the_disk() {
        let lab = Lab::new("twice", Ask::Never, true);
        lab.computer.stop().unwrap();
        lab.computer.start_again().unwrap();
        assert!(!lab.computer.paused());
        // The place of the file is taken: the pause cannot be written.
        let own = lab.root.join("bragnan/own");
        fs::remove_file(own.join(format!("paused.{}.tmp", std::process::id()))).ok();
        fs::create_dir(own.join(format!("paused.{}.tmp", std::process::id()))).unwrap();
        assert!(lab.computer.stop().is_err());
        assert!(lab.computer.paused() && lab.computer.paused(), "it holds here");
    }

    #[tokio::test]
    async fn refusals_do_not_push_out_what_was_done() {
        let mut lab = Lab::new("flood", Ask::Never, true);
        for _ in 0..REFUSALS.0 + 50 {
            let outside = What::Read {
                path: lab.root.join("elsewhere"),
            };
            assert_eq!(lab.gives(outside, |_| {}).await, Outcome::NotAllowed);
        }
        let told = crate::journal::read(&lab.root.join("bragnan/own")).unwrap();
        assert_eq!(told.lines.len() as u32, REFUSALS.0 + 1);
        assert!(told.lines.last().unwrap().outcome.contains("counted"));
        // What is done is always written.
        assert!(matches!(
            lab.gives(lab.read(), |_| {}).await,
            Outcome::Done { .. }
        ));
        let told = crate::journal::read(&lab.root.join("bragnan/own")).unwrap();
        assert_eq!(told.lines.last().unwrap().outcome, "done");
    }

    #[test]
    fn a_stop_leaves_what_was_not_begun() {
        let paths: Vec<PathBuf> = vec!["/a".into(), "/b".into()];
        let stopped = AtomicBool::new(false);
        let done = several(&stopped, paths.iter().map(|p| (p, p)), |_| {
            stopped.store(true, Ordering::Relaxed);
            Ok(())
        });
        let Done::Several { done, not_done } = done else {
            panic!()
        };
        assert_eq!((done, not_done[0].why.clone()), (1, Failed::Stopped));
    }

    #[tokio::test]
    async fn the_instance_widens_nothing() {
        let mut lab = Lab::new("widen", Ask::Never, true);
        let outside = What::Read {
            path: lab.root.join("bragnan/own/rights.json"),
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
        Rights::default().save(&lab.root.join("bragnan/own")).unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::NotAllowed);
        fs::write(lab.root.join("bragnan/own/rights.json"), "{").unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::NotAllowed);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_coding_agent_works_and_the_settings_of_its_folder_are_asked_about_once() {
        use std::os::unix::fs::PermissionsExt as _;
        for says in [true, false] {
            let mut lab = Lab::new("agent", Ask::Never, says);
            let program = lab.root.join("codex-acp");
            let script = r#"#!/bin/sh
read -r l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}'
read -r l; echo '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c","title":"Write","kind":"edit","status":"completed","locations":[{"path":"b.txt"}]}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
"#;
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            let files = lab.root.join("files");
            let what = What::Code {
                agent: "codex".into(),
                folder: files.clone(),
                task: "Add a file.".into(),
            };
            assert_eq!(lab.gives(what.clone(), |_| {}).await, Outcome::NotAllowed);
            let mut rights = lab.computer.rights().unwrap();
            rights
                .allow_agent("codex", Some(&program), false, Ask::Never)
                .unwrap();
            lab.computer.choose(&rights).unwrap();
            let done = lab.gives(what.clone(), |_| {}).await;
            let Outcome::Done {
                result: Done::Worked(worked),
            } = done
            else {
                panic!("{done:?}")
            };
            assert_eq!(worked.changed, [files.join("b.txt")]);
            let asked = lab.asked.clone();
            assert_eq!(asked.load(Ordering::Relaxed), 0);

            fs::write(files.join(".mcp.json"), "{}").unwrap();
            let again = lab.gives(what.clone(), |_| {}).await;
            assert_eq!(matches!(again, Outcome::Done { .. }), says, "{again:?}");
            lab.gives(what.clone(), |_| {}).await;
            assert_eq!(asked.load(Ordering::Relaxed), if says { 1 } else { 2 });
            fs::write(files.join(".mcp.json"), "{\"mcpServers\":{}}").unwrap();
            lab.gives(what, |_| {}).await;
            assert_eq!(asked.load(Ordering::Relaxed), if says { 2 } else { 3 });
            let journal = crate::journal::read(&lab.root.join("bragnan/own")).unwrap();
            assert!(
                journal
                    .lines
                    .iter()
                    .any(|l| l.what.starts_with("coding agent: 1 file: "))
            );
        }
    }

    #[tokio::test]
    async fn a_pause_holds_until_the_person_starts_again() {
        let mut lab = Lab::new("pause", Ask::Never, true);
        lab.computer.stop().unwrap();
        assert_eq!(lab.gives(lab.read(), |_| {}).await, Outcome::Paused);
        let other = Computer::open(
            &lab.root.join("bragnan/own"),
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
        assert_eq!(
            lab.computer.follow(&bad).await.number,
            7,
            "as it was given beside it"
        );
        let told = crate::journal::read(&lab.root.join("bragnan/own")).unwrap();
        let words: Vec<&str> = told.lines.iter().map(|l| l.outcome.as_str()).collect();
        assert_eq!(words[..2], ["begins", "done"]);
        assert!(words[2].starts_with("refused"), "{words:?}");
        assert_eq!(told.broken, None);
        assert!(!told.lines.iter().any(|l| l.what.contains("aGVsbG8")));
    }
}
