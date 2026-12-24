//! Asking the person, where they write.

use std::io::{IsTerminal as _, Write as _};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use tokio::sync::{Mutex, mpsc};
use tokio::time::Instant;

/// Someone can answer.
pub fn someone() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// One line as it was typed; none when the input ended.
fn typed(prompt: &str) -> Result<Option<String>> {
    eprint!("{prompt}");
    std::io::stderr().flush().ok();
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line)?;
    Ok((read > 0).then(|| line.trim_end_matches(['\r', '\n']).to_owned()))
}

/// One line; none when the input ended.
pub fn line(prompt: &str) -> Result<Option<String>> {
    Ok(typed(prompt)?.map(|line| line.trim().to_owned()))
}

/// Yes, only when it is said.
pub fn sure(question: &str) -> Result<bool> {
    if !someone() {
        bail!("{question} Say so with --yes: nobody can answer here");
    }
    Ok(
        line(&format!("{question} [y/N] "))?
            .is_some_and(|a| matches!(a.to_lowercase().as_str(), "y" | "yes")),
    )
}

/// A password or a key, not shown while it is typed.
pub fn password(prompt: &str) -> Result<String> {
    struct Echo;
    impl Drop for Echo {
        fn drop(&mut self) {
            let _ = Command::new("stty").arg("echo").status();
        }
    }
    if !someone() {
        bail!("this asks for a password, and nobody can type it here");
    }
    let _shown_again = Echo;
    let hidden = Command::new("stty")
        .arg("-echo")
        .status()
        .is_ok_and(|s| s.success());
    if !hidden {
        bail!("the typing cannot be hidden on this terminal: change this setting in the app");
    }
    let password = typed(prompt)?.context("nothing was typed")?;
    eprintln!();
    Ok(password)
}

/// Nobody reads a question faster: an answer that comes before was typed for something else.
const READS: Duration = Duration::from_millis(800);

/// What is typed here while a program goes on: one reader for every question, so that one without an answer
/// leaves nobody behind to take the answer to the next.
pub struct Typed(Mutex<mpsc::Receiver<String>>);

impl Typed {
    pub fn new() -> Self {
        let (typed, lines) = mpsc::channel(8);
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                let Ok(line) = line else { return };
                if typed.blocking_send(line).is_err() {
                    return;
                }
            }
        });
        Self(Mutex::new(lines))
    }

    /// Yes, only when it is said after the question.
    pub async fn sure(&self, question: &str) -> bool {
        let mut lines = self.0.lock().await;
        loop {
            #[cfg(unix)]
            rustix::termios::tcflush(std::io::stdin(), rustix::termios::QueueSelector::IFlush).ok();
            while lines.try_recv().is_ok() {}
            eprint!("{question} [y/N] ");
            std::io::stderr().flush().ok();
            let asked = Instant::now();
            let Some(line) = lines.recv().await else {
                return false;
            };
            if asked.elapsed() < READS {
                eprintln!("\nThis came too soon to be an answer.");
                continue;
            }
            return matches!(line.trim().to_lowercase().as_str(), "y" | "yes");
        }
    }
}
