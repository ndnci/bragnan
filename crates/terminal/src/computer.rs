//! `bragnan computer`: Bragnan on this computer, without a window (ADR-0144). What is allowed is chosen here
//! and kept here; the app shows it, and cannot change it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use bragnan_computer::choose::runs_anything;
use bragnan_computer::follow::{self, Computer, Person};
use bragnan_computer::journal::{self, Journal};
use bragnan_computer::link;
use bragnan_computer::order::{Order, What};
use bragnan_computer::rights::{Ask, Rights};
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

fn state(own: &Store, folder: &Path, out: Out) -> Result<()> {
    let (session, rights, paused) = (own.load().ok(), Rights::load(folder)?, follow::paused(folder));
    let folders = rights.folders.iter().map(|f| {
        let how = if f.write { "read and change" } else { "read" };
        vec![
            clean(&f.path.display().to_string()),
            how.to_owned(),
            who_asks(f.ask).to_owned(),
        ]
    });
    let programs = rights.programs.iter().map(|p| {
        vec![
            clean(&p.path.display().to_string()),
            "run".to_owned(),
            who_asks(p.ask).to_owned(),
        ]
    });
    let rows = folders.chain(programs).collect();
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
                clean(&path.display().to_string())
            ))?
        {
            bail!("not allowed");
        }
        rights.allow_program(path, ask.into())?;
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
            let at = l.at.replace_nanosecond(0).unwrap_or(l.at);
            vec![at.to_string(), clean(&l.outcome), clean(&l.what)]
        })
        .collect();
    out.list(
        &json!({ "lines": lines, "broken": read.broken }),
        &["When", "", "What"],
        rows,
        "Nothing was done here.",
    );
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
                format!("{} folders, {} programs", count("folders"), count("programs")),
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

/// The person in front of this terminal.
struct Here;

fn in_words(what: &What) -> String {
    match what {
        What::Run {
            program,
            args,
            folder,
        } => {
            let args: Vec<String> = args.iter().map(|a| format!("\n    {a:?}")).collect();
            format!(
                "run {:?} in {:?}{}{}",
                program,
                folder,
                if args.is_empty() { "" } else { " with" },
                args.concat()
            )
        }
        other => other.line(),
    }
}

impl Person for Here {
    async fn accepts(&self, order: &Order) -> bool {
        if !ask::someone() {
            eprintln!("Refused, nobody can answer here: {}", clean(&order.what.line()));
            return false;
        }
        let outside = if order.outside {
            "\nThis request has read something from outside (a page, a message): look twice."
        } else {
            ""
        };
        let question = format!(
            "\nBragnan wants to {}{outside}\nLet it?",
            clean(&in_words(&order.what))
        );
        tokio::task::spawn_blocking(move || ask::sure(&question).unwrap_or(false))
            .await
            .unwrap_or(false)
    }

    fn sees(&self, what: Option<&What>) {
        if let Some(what) = what {
            eprintln!("Now: {}", clean(&what.line()));
        }
    }
}

async fn serve(own: &Store, folder: &Path) -> Result<()> {
    follow::never_as_administrator()?;
    let known = link::known(own).await?;
    let computer = Arc::new(Computer::open(folder, known, Here)?);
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
            computer.let_go_current();
            // A moment for a program to be stopped.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            done.map_err(Into::into)
        }
    }
}
