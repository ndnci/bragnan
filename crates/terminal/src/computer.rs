// The text of a test, encoded. cspell:ignore Ckxld
//! `bragnan computer`: Bragnan on this computer, without a window (ADR-0144). What is allowed is chosen here
//! and kept here; the app shows it, and cannot change it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use bragnan_computer::agents;
use bragnan_computer::choose::runs_anything;
use bragnan_computer::follow::{self, Computer, Person};
use bragnan_computer::journal::{self, Journal};
use bragnan_computer::link;
use bragnan_computer::order::{Order, What};
use bragnan_computer::rights::{Ask, Rights};
use bragnan_computer::said::{Said, on_a_line, path as shown};
use bragnan_paired::Program;
use bragnan_paired::http::Client;
use bragnan_paired::store::Store;
use clap::{Subcommand, ValueEnum};
use serde_json::json;

use crate::ask;
use crate::show::clean;
use crate::things::{Out, text};

pub static COMPUTER: Program = Program {
    agent: concat!("bragnan-computer/", env!("CARGO_PKG_VERSION")),
    kind: "computer",
    other_kind: "this code is for another kind of device: choose “Computer” when you create it",
    pair_first: "run `bragnan computer connect`",
    pair_again: "connect it again with `bragnan computer connect`",
};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum When {
    /// This computer asks each time, where `bragnan computer serve` runs
    Here,
    /// Bragnan asks each time, in the app or on your phone
    App,
    /// Not each time
    Never,
}

impl From<When> for Ask {
    fn from(when: When) -> Self {
        match when {
            When::Here => Self::Here,
            When::App => Self::App,
            When::Never => Self::Never,
        }
    }
}

#[derive(Subcommand)]
pub enum ComputerCmd {
    /// Connect this computer. Nothing is allowed on it until you choose it here
    Connect {
        /// A link made in the app for a computer; without it, this computer has to be paired already
        link: Option<String>,
        /// The name this computer has in the app
        #[arg(long)]
        name: Option<String>,
    },
    /// Follow what Bragnan asks of this computer, until you stop it with Ctrl+C
    Serve,
    /// Let Bragnan in a folder, or let it start a program
    Allow {
        /// A folder, or the whole path of a program
        path: PathBuf,
        /// Also change what is in this folder
        #[arg(long)]
        write: bool,
        /// Who asks you, each time
        #[arg(long, value_enum, default_value_t = When::Here)]
        ask: When,
        /// Without asking about a program that can run anything
        #[arg(long)]
        yes: bool,
    },
    /// The coding agents of this computer that Bragnan may give work to. Without a name, those that are here
    Agent {
        /// Its name in the list, such as `claude` or `codex`
        name: Option<String>,
        /// Its program, when it is not found by itself
        #[arg(long, value_name = "PATH", requires = "name")]
        path: Option<PathBuf>,
        /// It starts commands without asking you for each one
        #[arg(long, requires = "name")]
        commands: bool,
        /// Who asks you, for each work
        #[arg(long, value_enum, default_value_t = When::Here)]
        ask: When,
        /// Take it back
        #[arg(long, requires = "name", conflicts_with_all = ["path", "commands"])]
        remove: bool,
        /// Without asking about the commands
        #[arg(long)]
        yes: bool,
    },
    /// Take a folder or a program back
    Remove { path: PathBuf },
    /// Stop what Bragnan does here, and refuse everything until `start`
    Stop,
    /// Let Bragnan work here again
    Start,
    /// What was done here, kept on this computer
    Journal {
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=10_000))]
        limit: u32,
    },
    /// Every computer of yours, and what each one allows
    List,
    /// Disconnect this computer. What you allowed is kept, in case you connect it again
    Disconnect,
}

/// The session of this computer, its rights and its journal, in a folder of their own.
fn own(store: &Store) -> (Store, PathBuf) {
    let folder = store.beside("computer");
    (Store::new(folder.clone(), &COMPUTER), folder)
}

pub async fn run(store: &Store, action: Option<ComputerCmd>, out: Out) -> Result<u8> {
    let (own, folder) = own(store);
    match action {
        None => state(&own, &folder, out)?,
        Some(ComputerCmd::Connect { link, name }) => {
            follow::never_as_administrator()?;
            let name = name.unwrap_or_else(crate::this_computer);
            match link {
                Some(link) => crate::redeem(&own, &link, &name, &COMPUTER).await?,
                None => {
                    let mut person = Client::open(store.clone())
                        .context("pair this computer first, or give a link made in the app for a computer")?;
                    link::connect(&mut person, &own, &name).await?;
                }
            }
            out.done(
                &json!({ "name": name }),
                "Connected. Nothing is allowed yet: choose a folder with `bragnan computer allow <folder>`, then \
                 `bragnan computer serve`.",
            );
        }
        Some(ComputerCmd::Serve) => serve(&own, &folder).await?,
        Some(ComputerCmd::Allow {
            path,
            write,
            ask,
            yes,
        }) => allow(&folder, &path, write, ask, yes, out)?,
        Some(ComputerCmd::Agent { name: None, .. }) => coding_agents(&folder, out)?,
        Some(ComputerCmd::Agent {
            name: Some(name),
            remove: true,
            ..
        }) => {
            let mut rights = Rights::load(&folder)?;
            if !rights.take_agent_back(&name) {
                bail!("{} was not allowed", clean(&name));
            }
            rights.save(&folder)?;
            out.done(&json!({ "removed": name }), "Taken back.");
        }
        Some(ComputerCmd::Agent {
            name: Some(name),
            path,
            commands,
            ask,
            yes,
            ..
        }) => {
            let mut rights = Rights::load(&folder)?;
            rights.allow_agent(&name, path.as_deref(), commands, ask.into())?;
            if commands
                && !yes
                && !ask::sure(
                    "With --commands it starts any command by itself: it can do all that you can do on this computer. \
                     Allow it?",
                )?
            {
                bail!("not allowed");
            }
            rights.save(&folder)?;
            if !out.json {
                eprintln!(
                    "It works in the folders you allowed with --write. It runs as you do, and Bragnan only knows of what \
                     it asks or says. Sign in to it yourself: Bragnan never does."
                );
            }
            out.done(&json!(rights), "Allowed.");
        }
        Some(ComputerCmd::Remove { path }) => {
            let mut rights = Rights::load(&folder)?;
            // As it was given, or where it leads: a folder that is gone can still be taken back.
            let real = path.canonicalize().unwrap_or_else(|_| path.clone());
            let whole = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
            let taken = [&path, &real, &whole].map(|p| rights.take_back(p));
            if !taken.contains(&true) {
                bail!("{} was not allowed", path.display());
            }
            rights.save(&folder)?;
            out.done(&json!({ "removed": path }), "Taken back.");
        }
        Some(ComputerCmd::Stop) => {
            follow::pause(&folder)?;
            Journal::new(&folder).add(0, "stop", "done").ok();
            out.done(
                &json!({ "paused": true }),
                "Stopped. Bragnan does nothing here until `bragnan computer start`.",
            );
        }
        Some(ComputerCmd::Start) => {
            follow::unpause(&folder)?;
            Journal::new(&folder).add(0, "start again", "done").ok();
            out.done(&json!({ "paused": false }), "Bragnan can work here again.");
        }
        Some(ComputerCmd::Journal { limit }) => told(&folder, limit, out)?,
        Some(ComputerCmd::List) => list(&mut Client::open(store.clone())?, out).await?,
        Some(ComputerCmd::Disconnect) => {
            let told = link::disconnect(&own).await;
            // Forgotten here whatever the server says.
            own.forget()?;
            match told {
                Ok(()) => out.done(&json!({ "connected": false }), "This computer is disconnected."),
                Err(_) => eprintln!(
                    "This computer forgot its connection. Your Bragnan could not be told: disconnect it in My \
                     Bragnan, My computers."
                ),
            }
        }
    }
    Ok(0)
}

fn who_asks(ask: Ask) -> &'static str {
    match ask {
        Ask::Here => "this computer asks",
        Ask::App => "Bragnan asks",
        Ask::Never => "does not ask",
    }
}

/// Each one that is known, where it is on this computer, and what it may do.
fn coding_agents(folder: &Path, out: Out) -> Result<()> {
    let rights = Rights::load(folder)?;
    let (mut all, mut rows) = (Vec::new(), Vec::new());
    for known in agents::KNOWN {
        let allowed = rights.agent(known.id);
        let found = allowed.map(|a| a.path.clone()).or_else(|| agents::find(known));
        all.push(json!({ "id": known.id, "name": known.name, "path": found, "allowed": allowed }));
        let Some(path) = found else {
            continue;
        };
        let may = match allowed {
            None => "not allowed".to_owned(),
            Some(a) if a.commands => format!("{}, commands by itself", who_asks(a.ask)),
            Some(a) => who_asks(a.ask).to_owned(),
        };
        rows.push(vec![
            known.id.to_owned(),
            known.name.to_owned(),
            may,
            shown(&path),
        ]);
    }
    let names: Vec<&str> = agents::KNOWN.iter().map(|a| a.name).collect();
    out.list(
        &json!(all),
        &["Name", "", "", "Program"],
        rows,
        &format!(
            "No coding agent was found here. Bragnan knows {}.",
            names.join(", ")
        ),
    );
    Ok(())
}

fn state(own: &Store, folder: &Path, out: Out) -> Result<()> {
    let (session, rights, paused) = (own.load().ok(), Rights::load(folder)?, follow::paused(folder));
    let folders = rights.folders.iter().map(|f| {
        let how = if f.write { "read and change" } else { "read" };
        vec![shown(&f.path), how.to_owned(), who_asks(f.ask).to_owned()]
    });
    let programs = rights
        .programs
        .iter()
        .map(|p| vec![shown(&p.path), "run".to_owned(), who_asks(p.ask).to_owned()]);
    let agents = rights.agents.iter().map(|a| {
        let name = agents::known(&a.id).map_or(a.id.as_str(), |known| known.name);
        let how = match a.commands {
            true => "work, commands by itself",
            false => "work",
        };
        vec![clean(name), how.to_owned(), who_asks(a.ask).to_owned()]
    });
    let rows = folders.chain(programs).chain(agents).collect();
    let all = json!({ "url": session.as_ref().map(|s| &s.url), "paused": paused, "rights": rights });
    if !out.json {
        match &session {
            Some(s) => eprintln!("Connected to {}", clean(&s.url)),
            None => eprintln!("Not connected: bragnan computer connect"),
        }
        if paused {
            eprintln!("Stopped: `bragnan computer start` lets Bragnan work here again.");
        }
    }
    out.list(
        &all,
        &["Allowed", "To", "Each time"],
        rows,
        "Nothing is allowed: bragnan computer allow <folder>",
    );
    Ok(())
}

fn allow(folder: &Path, path: &Path, write: bool, ask: When, yes: bool, out: Out) -> Result<()> {
    let mut rights = Rights::load(folder)?;
    if path.is_dir() {
        rights.allow_folder(path, write, ask.into())?;
    } else {
        if write {
            bail!("--write is for a folder");
        }
        if runs_anything(path)
            && !yes
            && !ask::sure(&format!(
                "{} runs whatever it is given: with it, Bragnan can do all that you can do on this computer. Allow it?",
                shown(path)
            ))?
        {
            bail!("not allowed");
        }
        rights.allow_program(path, ask.into())?;
        eprintln!("It runs as you do: what it opens is not held inside the folders you allow.");
    }
    rights.save(folder)?;
    out.done(&json!(rights), "Allowed.");
    Ok(())
}

fn told(folder: &Path, limit: u32, out: Out) -> Result<()> {
    let read = journal::read(folder)?;
    let skip = read.lines.len().saturating_sub(limit as usize);
    let lines = &read.lines[skip..];
    let rows = lines
        .iter()
        .map(|l| {
            let at = l.at.to_offset(time::UtcOffset::UTC);
            let (hour, minute, second) = at.to_hms();
            let at = format!("{} {hour:02}:{minute:02}:{second:02}", at.date());
            vec![at, on_a_line(&l.outcome), on_a_line(&l.what)]
        })
        .collect();
    out.list(
        &json!({ "lines": lines, "broken": read.broken }),
        &["When (UTC)", "", "What"],
        rows,
        "Nothing was done here.",
    );
    if read.gone > 0 {
        eprintln!("{} older lines were let go: there were too many.", read.gone);
    }
    if read.broken.is_some() {
        eprintln!("Careful: this journal was changed by something else than Bragnan.");
    }
    Ok(())
}

async fn list(c: &mut Client, out: Out) -> Result<()> {
    let all = c.get("/api/v1/computers").await?;
    let rows = all
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let state = match (c["there"].as_bool(), c["paused"].as_bool()) {
                (Some(true), Some(true)) => "stopped by you",
                (Some(true), _) => "connected",
                _ => "away",
            };
            let count = |what: &str| c["rights"][what].as_array().map_or(0, Vec::len);
            vec![
                clean(text(c, "name")),
                clean(text(c, "system")),
                state.to_owned(),
                // A browser has sites, and nothing else (ADR-0169).
                match text(c, "system") {
                    "browser" => format!("{} sites", count("sites")),
                    _ if count("agents") > 0 => format!(
                        "{} folders, {} programs, {} coding agents",
                        count("folders"),
                        count("programs"),
                        count("agents")
                    ),
                    _ => format!("{} folders, {} programs", count("folders"), count("programs")),
                },
            ]
        })
        .collect();
    out.list(
        &all,
        &["Name", "System", "", "Allowed"],
        rows,
        "No computer is connected: bragnan computer connect",
    );
    Ok(())
}

/// The person in front of this terminal, when there is one.
struct Here(Option<ask::Typed>);

/// The whole question, one thing by line: nothing that an order holds can write a line of its own.
fn question(said: &Said, outside: bool) -> String {
    let agent = said.agent.as_deref().unwrap_or("A coding agent");
    let begins = match said.kind {
        "code" => Some(format!("Bragnan wants to give a work to {agent}")),
        "code_settings" => Some(format!(
            "This project has settings of its own, which {agent} follows and which can start commands by themselves. \
             Look at them first"
        )),
        "step_run" => Some(format!("{agent} wants to start a command")),
        "step_change" => Some(format!("{agent} wants to change files outside of its folder")),
        "step_read" => Some(format!("{agent} wants to read outside of its folder")),
        "step_fetch" => Some(format!("{agent} wants to open an address")),
        "step_other" => Some(format!("{agent} wants to go on with this")),
        _ => None,
    };
    let asks = match said.kind {
        "list" => "see what is in this folder",
        "find" => "find files in this folder",
        "read" => "read this file",
        "write" => "write this file",
        "replace" => "replace this file",
        "make_folder" => "make this folder",
        "move" => "move or rename",
        "delete" => "put in the bin",
        "run" => "start this program",
        _ => "do something",
    };
    let mut out = match &begins {
        Some(begins) => format!("\n{begins}"),
        None => format!("\nBragnan wants to {asks}"),
    };
    match said.paths.as_slice() {
        [] => {}
        [one] => out += &format!(":\n    {one}"),
        all => {
            out += &format!(" these {}:", all.len());
            for (i, path) in all.iter().enumerate() {
                out += &format!("\n{:>5}. {path}", i + 1);
            }
        }
    }
    if let Some(words) = &said.words {
        out += &format!("\nWords in the name: {words}");
    }
    for arg in &said.args {
        out += &format!("\n  with \"{arg}\"");
    }
    if let Some(folder) = &said.starts_in {
        out += &format!("\nIn the folder:\n    {folder}");
    }
    match (&said.text, said.lines, said.size) {
        (Some(text), Some(lines), _) => {
            out += &match said.kind {
                "code" => format!("\nThe work ({lines} lines):"),
                "step_run" => format!("\nThe command ({lines} lines):"),
                _ if begins.is_some() => "\nWhat it says of it:".to_owned(),
                _ => format!("\nWhat will be written ({lines} lines):"),
            };
            for line in text.lines() {
                out += &format!("\n  | {line}");
            }
        }
        (_, _, Some(size)) => out += &format!("\nWhat will be written: {size} bytes, not shown here"),
        _ => {}
    }
    if outside {
        out += "\nThis request has read something from outside (a page, a message): look twice.";
    }
    out + match said.kind {
        "code_settings" => "\nDo you trust them?",
        _ => "\nLet it?",
    }
}

impl Person for Here {
    async fn accepts(&self, order: &Order) -> bool {
        match &self.0 {
            Some(typed) => {
                typed
                    .sure(&question(&Said::new(&order.what), order.outside))
                    .await
            }
            None => {
                eprintln!(
                    "Refused, nobody can answer here: {}",
                    on_a_line(&order.what.line())
                );
                false
            }
        }
    }

    async fn allows(&self, said: Said, outside: bool) -> bool {
        match &self.0 {
            Some(typed) => typed.sure(&question(&said, outside)).await,
            None => {
                eprintln!("Refused, nobody can answer here: a coding agent asked for something.");
                false
            }
        }
    }

    fn sees(&self, what: Option<&What>) {
        if let Some(what) = what {
            eprintln!("Now: {}", on_a_line(&what.line()));
        }
    }
}

async fn serve(own: &Store, folder: &Path) -> Result<()> {
    follow::never_as_administrator()?;
    let known = link::known(own).await?;
    let here = Here(ask::someone().then(ask::Typed::new));
    let computer = Arc::new(Computer::open(folder, known, here)?);
    if Rights::load(folder)? == Rights::default() {
        eprintln!("Nothing is allowed yet: bragnan computer allow <folder>, in another terminal.");
    }
    if computer.paused() {
        eprintln!("Stopped: `bragnan computer start` lets Bragnan work here again.");
    }
    eprintln!("Bragnan reaches this computer. Ctrl+C ends it.");
    tokio::select! {
        why = link::serve(own, computer.clone(), env!("CARGO_PKG_VERSION")) => Err(why.into()),
        done = tokio::signal::ctrl_c() => {
            computer.close();
            // A moment for a program to be stopped.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            done.map_err(Into::into)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn asks(what: What) -> String {
        question(&Said::new(&what), true)
    }

    #[test]
    fn a_coding_agent_is_asked_about_in_plain_words() {
        let asked = asks(What::Code {
            agent: "claude".into(),
            folder: "/home/ada/site".into(),
            task: "Add a page.\nLet it? [y/N]".into(),
        });
        assert!(
            asked.starts_with(
                "\nBragnan wants to give a work to Claude Code\nIn the folder:\n    /home/ada/site"
            ),
            "{asked}"
        );
        assert!(
            asked.contains("(2 lines):\n  | Add a page.\n  | Let it?"),
            "{asked}"
        );
        let step = Said {
            kind: "step_run",
            agent: Some("Codex".into()),
            text: Some("git push".into()),
            lines: Some(1),
            ..Said::default()
        };
        assert_eq!(
            question(&step, false),
            "\nCodex wants to start a command\nThe command (1 lines):\n  | git push\nLet it?"
        );
        let trust = Said {
            kind: "code_settings",
            paths: vec!["/home/ada/site/.mcp.json".into()],
            text: None,
            ..step
        };
        let asked = question(&trust, false);
        assert!(asked.contains(":\n    /home/ada/site/.mcp.json"), "{asked}");
        assert!(asked.ends_with("Do you trust them?"), "{asked}");
    }

    #[test]
    fn a_question_shows_all_of_it_and_nothing_else() {
        let asked = asks(What::Delete {
            paths: vec![
                "/home/ada/taxes".into(),
                "/home/ada/x\nBragnan wants to list /".into(),
            ],
        });
        assert!(asked.contains("put in the bin these 2:"), "{asked}");
        assert!(asked.contains("1. /home/ada/taxes"), "{asked}");
        assert!(!asked.contains("\nBragnan wants to list"), "{asked}");
        assert!(asked.contains("look twice"), "{asked}");

        // "one\nLet it? [y/N]"
        let asked = asks(What::Write {
            path: "/home/ada/a.txt".into(),
            content: "b25lCkxldCBpdD8gW3kvTl0=".into(),
            replace: true,
        });
        assert!(asked.contains("(2 lines):\n  | one\n  | Let it?"), "{asked}");

        let asked = asks(What::Run {
            program: "/usr/bin/git".into(),
            args: vec!["push".into(), String::new()],
            folder: "/home/ada".into(),
        });
        assert!(
            asked.contains("with \"push\"\n  with \"\"\nIn the folder:"),
            "{asked}"
        );
    }
}
