//! `bragnan` on a person's computer (ADR-0113): their assistant in a terminal, over the HTTP API.

mod acp;
mod api;
mod apps;
mod ask;
mod automations;
mod bank;
mod brief;
mod calls;
mod checks;
mod computer;
mod contacts;
mod copies;
mod features;
mod goals;
mod guidance;
mod health_data;
mod homes;
mod layouts;
mod notes;
mod packs;
mod pages;
mod people;
mod places;
mod proposals;
mod run;
mod settings;
mod show;
mod spaces;
mod tables;
mod talk;
mod things;
mod trouble;
mod versions;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, Result, bail};
use bragnan_core::backgrounds::READY;
use bragnan_paired::http::{self, Client};
use bragnan_paired::store::Store;
use bragnan_paired::{Program, pair};
use clap::builder::PossibleValuesParser;
use clap::{Args, Parser, Subcommand};

use crate::show::{Ink, clean};
use crate::things::Out;

static TERMINAL: Program = Program {
    agent: concat!("bragnan-terminal/", env!("CARGO_PKG_VERSION")),
    kind: "cli",
    other_kind: "this code is for another kind of device: choose “Terminal” when you create it",
    pair_first: "run `bragnan pair`",
    pair_again: "pair it again with `bragnan pair`",
};

/// Your Bragnan, in a terminal. Without a command, a conversation.
#[derive(Parser)]
#[command(name = "bragnan", version, propagate_version = true)]
pub struct Cli {
    /// What the server answered, as JSON, for scripts
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Args, Default)]
struct WithArgs {
    /// Send this file of the computer too (can be repeated)
    #[arg(long = "file", short = 'f', value_name = "PATH")]
    files: Vec<PathBuf>,
    /// Talk about this topic
    #[arg(long, short = 't', conflicts_with = "new")]
    topic: Option<String>,
    /// Start a new topic
    #[arg(long, short = 'n')]
    new: bool,
    /// A deep research: more time, many sources
    #[arg(long)]
    deep: bool,
    /// How much it thinks before it answers: at once, or longer (it costs more). As usual without it
    #[arg(long, value_name = "HOW")]
    think: Option<talk::Think>,
    /// It cannot wait: your other requests stop where they are, and go on by themselves after it
    #[arg(long)]
    urgent: bool,
    /// It checks its answer against what you asked, and corrects it, before it gives it (longer, and it costs more)
    #[arg(long)]
    check: bool,
    /// A quick answer: a few searches at most, and less checked
    #[arg(long, conflicts_with_all = ["deep", "goal", "check"])]
    fast: bool,
    /// It stops asking you before it acts in this conversation, but for a few things such as paying
    #[arg(long)]
    accept_all: bool,
    /// The message is a goal: your assistant goes on by itself, turn after turn, until it is reached
    #[arg(long, conflicts_with = "private")]
    goal: bool,
    /// The most it may spend, in the currency of your Bragnan
    #[arg(long, value_name = "AMOUNT", value_parser = talk::amount)]
    budget: Option<f64>,
    /// How long it may work, in minutes
    #[arg(long, value_name = "MINUTES", value_parser = clap::value_parser!(i32).range(1..))]
    minutes: Option<i32>,
    /// Without what you usually give your requests (`bragnan settings`, usual-…)
    #[arg(long)]
    plain: bool,
    /// The model that answers
    #[arg(long, short = 'm')]
    model: Option<String>,
    /// A private conversation: nothing is remembered, and it deletes itself. `--private=blank`: without
    /// anything about you
    #[arg(long, value_name = "HOW", num_args = 0..=1, require_equals = true,
          default_missing_value = "memory", conflicts_with = "topic")]
    private: Option<talk::Private>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Pair this computer: in the app, My Bragnan, Devices, Pair a device, Terminal
    Pair {
        /// The link the app shows, or the address of your Bragnan; asked when left out
        link: Option<String>,
        /// The name this computer has in your sessions
        #[arg(long)]
        name: Option<String>,
    },
    /// Sign this computer out
    Logout,
    /// Which Bragnan this computer is paired with, and who you are there
    Status,
    /// Ask once; what a pipe gives goes with it. Ends with 0 answered, 1 failed, 3 waits for you
    Ask {
        /// What you want
        words: Vec<String>,
        #[command(flatten)]
        with: WithArgs,
        /// Do not wait for the answer
        #[arg(long)]
        detach: bool,
    },
    /// Talk with your assistant
    Chat {
        #[command(flatten)]
        with: WithArgs,
    },
    /// Say in another language what somebody says: words, or a line at a time without words
    Interpret {
        /// The language it is said in, by its code or its English name; yours without it
        #[arg(long, value_name = "LANGUAGE")]
        from: Option<String>,
        /// The language of the other person
        #[arg(long, value_name = "LANGUAGE")]
        to: String,
        words: Vec<String>,
    },
    /// Your topics
    Topics,
    /// What it follows in one of your topics, or in a shared space: how to answer, which model, which files
    Instructions(guidance::Args),
    /// Your requests: see them, follow them, stop them
    #[command(args_conflicts_with_subcommands = true)]
    Requests {
        #[command(subcommand)]
        action: Option<RequestCmd>,
        /// Only those with these words
        search: Option<String>,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
    /// Your private conversations that are still there
    Private {
        /// Delete this one now
        #[arg(long, value_name = "ID", conflicts_with = "delete_all")]
        delete: Option<String>,
        /// Delete them all now
        #[arg(long)]
        delete_all: bool,
    },
    /// Your morning brief: what matters today, at the time you choose
    Brief {
        #[command(subcommand)]
        action: Option<BriefCmd>,
    },
    /// Somebody's address or number, in the address books you connected
    #[command(args_conflicts_with_subcommands = true)]
    Contacts {
        #[command(subcommand)]
        action: Option<ContactsCmd>,
        /// A name, an organization, an address or a number
        words: Vec<String>,
    },
    /// Your bank accounts, read only: their balances, their lines, a statement file
    Bank {
        #[command(subcommand)]
        action: Option<BankCmd>,
    },
    /// What your phone says of your steps, sleep, heart, weight and workouts
    #[command(args_conflicts_with_subcommands = true)]
    HealthData {
        /// The first day (2026-05-04); the last 30 days by default
        #[arg(long)]
        from: Option<String>,
        /// The last day
        #[arg(long)]
        to: Option<String>,
        #[command(subcommand)]
        action: Option<HealthDataCmd>,
    },
    /// What waits for your answer, and what you did not read
    Inbox {
        /// Answer what waits, one by one
        #[arg(long)]
        answer: bool,
    },
    /// What your assistant remembers
    Memory {
        #[command(subcommand)]
        action: Option<MemoryCmd>,
    },
    /// Your files
    #[command(args_conflicts_with_subcommands = true)]
    Files {
        #[command(subcommand)]
        action: Option<FileCmd>,
        /// Only those with these words in their name, wherever they are
        search: Option<String>,
        /// A folder, such as Work/2027
        #[arg(long = "in", value_name = "FOLDER")]
        folder: Option<String>,
        /// What is in the trash
        #[arg(long)]
        trash: bool,
    },
    /// Your chat apps, and the groups and topics where your assistant answers you
    Chats {
        #[command(subcommand)]
        action: Option<ChatsCmd>,
    },
    /// Your tasks
    #[command(args_conflicts_with_subcommands = true)]
    Tasks {
        #[command(subcommand)]
        action: Option<TaskCmd>,
        /// Only those with these words
        search: Option<String>,
        /// Those done too
        #[arg(long)]
        all: bool,
    },
    /// Your tables: see them, their rows, add some, import a file
    #[command(args_conflicts_with_subcommands = true)]
    Tables {
        #[command(subcommand)]
        action: Option<TableCmd>,
        /// Only those with these words
        search: Option<String>,
    },
    /// Your pages: what you put in sight, arranged as you like
    Pages {
        #[command(subcommand)]
        action: Option<PageCmd>,
    },
    /// Your homes: how their lights, shutters and sensors are, command them, and who else opens them
    Home {
        #[command(subcommand)]
        action: Option<HomeCmd>,
    },
    /// Programs of yours that run before or after an action, and can ask you or refuse it
    Checks {
        #[command(subcommand)]
        action: Option<CheckCmd>,
    },
    /// The video calls your assistant joins for you, to make the notes
    Calls {
        #[command(subcommand)]
        action: Option<CallCmd>,
    },
    /// What your assistant keeps at by itself, turn after turn
    Goals {
        #[command(subcommand)]
        action: Option<GoalCmd>,
    },
    /// The conversations of your shared spaces, which all their members read
    Spaces {
        #[command(subcommand)]
        action: Option<SpaceCmd>,
        /// Only those of this space
        #[arg(long = "in", value_name = "SPACE")]
        space: Option<String>,
    },
    /// Skills, automations, connections and instructions that go together
    Packs {
        #[command(subcommand)]
        action: Option<PackCmd>,
    },
    /// Your apps, and their pages on the web
    Apps {
        #[command(subcommand)]
        action: Option<AppCmd>,
    },
    /// Your automations: see them, pause them, ask Bragnan to repair or change one
    Automations {
        #[command(subcommand)]
        action: Option<AutomationCmd>,
    },
    /// Your settings
    Settings {
        #[command(subcommand)]
        action: Option<SettingsCmd>,
    },
    /// What this Bragnan can do for everyone: see it, turn it on or off
    #[command(args_conflicts_with_subcommands = true)]
    Features {
        #[command(subcommand)]
        action: Option<FeatureCmd>,
        /// Only those with these words
        search: Option<String>,
    },
    /// Every version of Bragnan and what it changed, for the administrators of the instance
    Versions {
        /// The one to read, such as `0.13.0`
        #[arg(value_name = "VERSION")]
        of: Option<String>,
        /// Your assistant says what matters in it, in a few lines
        #[arg(long, requires = "of")]
        summary: bool,
        /// Your assistant translates its notes into your language
        #[arg(long, requires = "of", conflicts_with = "summary")]
        translate: bool,
    },
    /// The instance, for its administrators
    Admin {
        #[command(subcommand)]
        action: AdminCmd,
    },
    /// Anything else the app does: words find an operation, GET, POST, PUT, PATCH or DELETE and a path call it
    Api {
        /// Words to find an operation, or a method and a path such as `GET /tasks`
        #[arg(required = true)]
        words: Vec<String>,
        /// The JSON to send: written here, `-` for the standard input, or `@file`
        #[arg(long, short = 'd')]
        data: Option<String>,
    },
    /// Open a screen of the app in the browser
    Open {
        /// Its name, such as `files` or `local models`, or its address
        screen: Vec<String>,
    },
    /// Bragnan on this computer: the folders and the programs you allow, what it did here
    Computer {
        #[command(subcommand)]
        action: Option<computer::ComputerCmd>,
    },
    /// Bragnan in a code editor that speaks the Agent Client Protocol: the editor starts this by itself
    Acp {
        /// Pair this computer first, as an editor asks it in a terminal of its own
        #[arg(long)]
        pair: bool,
    },
    /// Each screen of the app, and what does the same here
    Places,
}

#[derive(Subcommand)]
enum FeatureCmd {
    /// Turn one on for everyone
    On {
        /// As `bragnan features` names it, such as `browser`
        feature: String,
        /// Do not ask first, for one that opens a way in or lets something out
        #[arg(long)]
        yes: bool,
    },
    /// Turn one off for everyone
    Off {
        /// As `bragnan features` names it, such as `browser`
        feature: String,
    },
    /// Ask the administrators to turn one on, or off when it is on
    Ask {
        /// As `bragnan features` names it, such as `browser`
        feature: String,
        /// Why you would like it, for them
        reason: Vec<String>,
    },
    /// Take the screens of one out of your own menus; it goes on working, and nobody else sees a change
    Hide { feature: String },
    /// Put them back in your menus
    Show { feature: String },
}

#[derive(Subcommand)]
enum RequestCmd {
    /// Every topic you asked about, one line each
    Topics {
        /// Only those with these words
        words: Vec<String>,
        #[arg(long, value_enum, default_value_t = things::TopicSort::LastAsked)]
        sort: things::TopicSort,
        /// The other way round
        #[arg(long)]
        reverse: bool,
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=200))]
        limit: u32,
    },
    /// Those with all these words, in the question, the answer or the topic
    Search {
        words: Vec<String>,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
    /// Let your assistant look for one, from what you remember of it
    Find {
        words: Vec<String>,
        /// Look in all of Bragnan: screens, settings, tasks, files, tables, automations, memory
        #[arg(long)]
        everywhere: bool,
    },
    /// See it work, then its answer; the last one without an id
    Follow { request: Option<String> },
    /// The helpers of a request, and what each does; the last request without an id
    Helpers {
        request: Option<String>,
        /// Stop this one alone, by its number: the request goes on without it
        #[arg(long, value_name = "NUMBER")]
        stop: Option<u32>,
    },
    /// The pages a request opened, and what else its searches found; the last request without an id
    Sources { request: Option<String> },
    /// The answers of several models to the same message, one after the other; the last request without an id
    Compare {
        request: Option<String>,
        /// Ask this model too, by its name; up to three
        #[arg(long = "model", value_name = "MODEL")]
        models: Vec<String>,
        /// Go on with this answer, by its number
        #[arg(long, value_name = "NUMBER", conflicts_with = "models")]
        keep: Option<usize>,
    },
    /// Make a link that shows a copy of its answer to anyone who has it; the last request without an id
    Share {
        request: Option<String>,
        /// Its whole conversation, not this answer alone
        #[arg(long)]
        whole: bool,
        /// How long the link works
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(u32).range(1..=90))]
        days: u32,
    },
    /// Your links to answers that still work
    Links {
        /// Stop this one, by its id or its words
        #[arg(long, value_name = "LINK")]
        stop: Option<String>,
    },
    /// Stop it for good
    Cancel { request: String },
    /// Make it wait
    Pause { request: String },
    /// Let it go on
    Resume { request: String },
    /// Get a quick answer from a request at work: it ends with what it has found, with less checked
    Fast {
        request: String,
        /// It takes the time it needs again
        #[arg(long)]
        off: bool,
    },
    /// In its conversation, what your assistant does is accepted beforehand, but for a few things such as paying; what waits goes on
    Accept {
        request: String,
        /// It asks you again before it acts
        #[arg(long)]
        off: bool,
    },
    /// It cannot wait: your other requests stop where they are, and go on by themselves after it
    Urgent {
        request: String,
        /// Not urgent any more: the others go on at once
        #[arg(long)]
        off: bool,
    },
    /// Launch one again and see it work, without writing it a second time; the last one without an id. One that failed or
    /// was stopped goes on with what it had found, one that is over gets another answer from the beginning
    Retry {
        request: Option<String>,
        /// From the beginning in every case; its first answer stays, beside the new one
        #[arg(long)]
        anew: bool,
    },
    /// Delete one for good, with its answer and its steps
    Delete {
        request: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum ContactsCmd {
    /// The address books that are read, and how they are
    Books,
    /// Read the contacts of a vCard file (.vcf), as a phone exports them
    Import {
        file: PathBuf,
        /// The address book of an earlier file, whose place it takes
        #[arg(long)]
        into: Option<String>,
    },
    /// Read an address book again now
    Sync { book: String },
    /// Take an address book out of Bragnan
    Remove {
        book: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum BankCmd {
    /// Payments and transfers, the latest first
    Lines {
        /// Words of the other side or of the text of a line
        words: Vec<String>,
        /// The first day (2026-05-04)
        #[arg(long)]
        from: Option<String>,
        /// The last day
        #[arg(long)]
        to: Option<String>,
        /// One account, by its name or its id
        #[arg(long)]
        account: Option<String>,
        /// Only what went out
        #[arg(long, conflicts_with = "came_in")]
        out: bool,
        /// Only what came in
        #[arg(long = "in")]
        came_in: bool,
    },
    /// Read a statement saved on the site of your bank (CSV, OFX, CAMT.053)
    Import {
        file: PathBuf,
        /// The statement read before, whose lines these ones join
        #[arg(long)]
        into: Option<String>,
        /// The currency of a CSV file, such as EUR
        #[arg(long)]
        currency: Option<String>,
        /// Without asking whether its lines are well understood
        #[arg(long)]
        yes: bool,
    },
    /// Read a bank again now
    Sync { bank: String },
    /// Take a bank out of Bragnan, with its lines
    Remove {
        bank: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum HealthDataCmd {
    /// Delete all of it from Bragnan; your phone keeps its own
    Remove {
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum BriefCmd {
    /// Set it up or change it; what you leave out stays as it is
    Set {
        /// HH:MM, in the time zone of your profile
        #[arg(long)]
        time: Option<String>,
        /// The days, such as mo,tu,we,th,fr
        #[arg(long, value_delimiter = ',')]
        days: Option<Vec<String>>,
        /// What it looks at: calendar, tasks, reminders, mail, inbox
        #[arg(long, value_delimiter = ',')]
        reads: Option<Vec<String>>,
        /// Something more to ask each time, in your own words
        #[arg(long)]
        words: Option<String>,
        /// At the limits the instance sets for one request: go on `past` them, or `stop` with what it has
        #[arg(long, value_parser = ["past", "stop"])]
        limits: Option<String>,
        /// The automations it tells by itself, those that come around its time: chosen (only those put there one by one),
        /// same_time, one_hour, two_hours or three_hours
        #[arg(long, value_parser = ["chosen", "same_time", "one_hour", "two_hours", "three_hours"])]
        gathers: Option<String>,
        /// The shared spaces whose automations it tells too, when they answer before it: `all`, `none`, or their names
        #[arg(long, value_delimiter = ',')]
        spaces: Option<Vec<String>>,
    },
    /// Pause it
    Off,
    /// Send it again after a pause
    On,
    /// Send one now
    Now,
    /// Remove it, with its history
    Remove,
}

#[derive(Subcommand)]
enum MemoryCmd {
    /// Find what it knows about something
    Search { words: Vec<String> },
    /// Everything, the latest first
    List {
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=200))]
        limit: u32,
    },
    /// Give it something to remember
    Add { words: Vec<String> },
    /// Make it forget something, for good
    Forget {
        memory: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// What it found when it read again what you wrote during the day
    Found {
        #[command(subcommand)]
        action: Option<FoundCmd>,
    },
    /// What it proposes to put together or to forget
    Tidy {
        #[command(subcommand)]
        action: Option<TidyCmd>,
    },
    /// The folders of your drives whose documents it keeps, and keeps up to date
    Folders {
        #[command(subcommand)]
        action: Option<FolderCmd>,
    },
}

#[derive(Subcommand)]
enum FoundCmd {
    /// What waits for your answer, and what was remembered lately
    List,
    /// Read now what you wrote since the last time
    Now,
    /// Have one remembered
    Yes {
        find: String,
        /// Your own words for it
        #[arg(long)]
        text: Option<String>,
    },
    /// Not to be remembered
    No { find: String },
    /// Take back one that was remembered
    Undo { find: String },
}

#[derive(Subcommand)]
enum TidyCmd {
    /// What waits for your answer, and what was put together lately
    List,
    /// Look over the memory now
    Now,
    /// Agree to one: the memories become one, or it is forgotten for good
    Yes {
        proposal: String,
        /// Your own words for the memory that stays
        #[arg(long)]
        text: Option<String>,
    },
    /// Leave the memories of one as they are
    No { proposal: String },
    /// Take apart what was put together
    Undo { proposal: String },
}

#[derive(Subcommand)]
enum FolderCmd {
    /// The folders, and how each one is
    List,
    /// Keep one: the drive, then the way to the folder ("Work/Contracts"), or nothing for the whole drive
    Add { drive: String, path: Option<String> },
    /// Look at one again now, also one that was given up
    Check { folder: String },
    /// No longer keep one up to date
    Remove {
        folder: String,
        /// Forget its documents too; otherwise they stay as they are
        #[arg(long)]
        forget: bool,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(clap::Args)]
struct FilesTo {
    #[arg(required = true)]
    files: Vec<String>,
    /// The folder they go to, such as Work/2027; without it, outside any folder
    #[arg(long = "in", value_name = "FOLDER")]
    folder: Option<String>,
    /// What to do when a name is already there; without it, nothing is done and you are told
    #[arg(long, value_name = "WHAT")]
    same_name: Option<things::SameName>,
}

#[derive(Subcommand)]
enum FileCmd {
    /// Bring one to this computer
    Get {
        file: String,
        /// Where: a folder, a name, or `-` for the standard output
        #[arg(long, short = 'o', value_name = "PATH")]
        to: Option<PathBuf>,
        /// Write over what is there
        #[arg(long)]
        force: bool,
    },
    /// Send some from this computer
    Put {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The folder they go to, such as Work/2027
        #[arg(long = "in", value_name = "FOLDER")]
        folder: Option<String>,
    },
    /// Edit a text file in your own editor ($EDITOR), and keep the earlier version
    Edit { file: String },
    /// Move files and folders to another folder; a folder is written with a `/` at its end, such as Work/2027/
    Mv(FilesTo),
    /// Copy files and folders, with everything inside
    Cp(FilesTo),
    /// Put one in the trash
    Trash { file: String },
    /// The notes a note names between double brackets, and those that name it
    Linked { file: String },
    /// What people wrote beside one
    Comments { file: String },
    /// Write a comment beside one
    Comment {
        file: String,
        #[arg(required = true)]
        text: Vec<String>,
        /// The words of the file it is about
        #[arg(long, value_name = "WORDS", conflicts_with = "answers")]
        about: Option<String>,
        /// The comment it answers
        #[arg(long, value_name = "ID")]
        answers: Option<String>,
    },
    /// Mark a comment as settled
    Settle {
        comment: String,
        /// Open it again
        #[arg(long)]
        open: bool,
    },
}

#[derive(Subcommand)]
enum TaskCmd {
    /// Add one
    Add {
        #[arg(required = true)]
        title: Vec<String>,
        /// A day such as 2027-03-31, or an instant such as 2027-03-31T18:00:00+02:00
        #[arg(long)]
        due: Option<String>,
        /// It comes back once done: daily, weekdays, weekly, biweekly, monthly or yearly (needs --due)
        #[arg(long, requires = "due")]
        repeat: Option<String>,
        #[arg(long)]
        notes: Option<String>,
    },
    /// It is done; one that repeats comes back
    Done { task: String },
    /// It is being done
    Start { task: String },
    /// It is to do again
    Reopen { task: String },
    /// Leave it to the assistant, which does it by itself
    Leave {
        task: String,
        /// On the day it is due, not as soon as it can
        #[arg(long)]
        on_its_day: bool,
    },
    /// The assistant no longer does it by itself
    Stop { task: String },
}

#[derive(Subcommand)]
enum AutomationCmd {
    /// What one does, and its last runs
    Show { automation: String },
    /// Nothing runs until you resume it
    Pause { automation: String },
    /// Turns a paused one on again
    Resume { automation: String },
    /// Runs one now
    Run { automation: String },
    /// What one put off to a later time: starts it now, or cancels it (`show` lists them)
    Later {
        automation: String,
        #[arg(value_parser = ["start", "cancel"])]
        action: String,
        /// The end of its id, when several wait; the next one otherwise
        run: Option<String>,
    },
    /// Shows what waits for you, the change Bragnan proposes or a program, and approves it
    Approve {
        automation: String,
        /// The next versions too, as long as their test passes and they go no further than this one
        #[arg(long)]
        always: bool,
        /// Without showing it nor asking
        #[arg(long)]
        yes: bool,
    },
    /// Declines the change Bragnan proposes, or the program that waits for you: it never runs
    Decline { automation: String },
    /// Whether new versions of its program run without asking: `on` or `off`
    Always {
        automation: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Whether its requests go on past the limits the instance sets for one request: `past` or `stop`
    Limits {
        automation: String,
        #[arg(value_parser = ["past", "stop"])]
        state: String,
    },
    /// How you want the work done each time its program wakes Bragnan: shown, or written again with what follows
    Rules {
        automation: String,
        words: Vec<String>,
        /// Takes your instructions away
        #[arg(long, conflicts_with = "words")]
        none: bool,
    },
    /// Whether the morning brief tells it, in one message and one request: `in`, `out`, or `auto` as the brief says for
    /// what comes around its time
    Brief {
        automation: String,
        #[arg(value_parser = ["in", "out", "auto"])]
        state: String,
    },
    /// The service that starts one with a webhook: its address, its last calls and why some were refused
    Webhook {
        automation: String,
        /// Which service calls: makes its secret, or asks for the one that the service gave you
        #[arg(long, value_parser = ["github", "stripe", "standard", "address", "program"])]
        from: Option<String>,
        /// Starts it as if the service had called
        #[arg(long = "try", conflicts_with = "from")]
        try_it: bool,
        /// Without asking, when another secret is replaced
        #[arg(long)]
        yes: bool,
    },
    /// Asks Bragnan to repair or change one: it knows its settings and its last runs, and shows you each change first
    Ask {
        automation: String,
        /// What to change, in your own words; without them, to repair what failed
        words: Vec<String>,
    },
}

#[derive(Subcommand)]
enum TableCmd {
    /// The rows of one
    Show {
        table: String,
        /// Only those with these words
        search: Option<String>,
        /// As one of its views filters and sorts them
        #[arg(long)]
        view: Option<String>,
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=500))]
        limit: u32,
    },
    /// Add a row: `bragnan tables add applications company=Acme state=Waiting`
    Add {
        table: String,
        #[arg(required = true, value_name = "COLUMN=VALUE")]
        cells: Vec<String>,
        /// When a row has the same value in this column, change it instead of adding one
        #[arg(long, value_name = "COLUMN")]
        once: Option<String>,
    },
    /// Change a row; `column=` empties a cell
    Set {
        table: String,
        /// The end of its id, or words only it has
        row: String,
        #[arg(required = true, value_name = "COLUMN=VALUE")]
        cells: Vec<String>,
    },
    /// Make a table from a CSV, TSV or Excel file, or from the .zip of a Notion export
    Import {
        file: PathBuf,
        /// Add its rows to this table instead
        #[arg(long, value_name = "TABLE")]
        into: Option<String>,
        /// The name of the new table
        #[arg(long, conflicts_with = "into")]
        name: Option<String>,
        /// Which sheet, when the file has several
        #[arg(long)]
        sheet: Option<String>,
        /// Rows that have the same value in this column are updated instead of being added again
        #[arg(long, value_name = "COLUMN")]
        compare: Option<String>,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Take one out, as a CSV file
    Export {
        table: String,
        /// Where: a folder, a name, or `-` for the standard output
        #[arg(long, short = 'o', value_name = "PATH")]
        to: Option<PathBuf>,
        /// Write over what is there
        #[arg(long)]
        force: bool,
    },
    /// What your assistant copies from connected services into your tables: where each copy is
    Copies {
        /// Let one go on from its last row, by its id or the name of the service
        #[arg(long, value_name = "COPY", conflicts_with = "stop")]
        go_on: Option<String>,
        /// Stop one: what is copied stays
        #[arg(long, value_name = "COPY")]
        stop: Option<String>,
    },
}

#[derive(Subcommand)]
enum AppCmd {
    /// Put the page of an app on the web, where anyone who has its address opens it; without one, those that are there
    Web {
        app: Option<String>,
        /// Whether visitors see what it reads through your connections
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        live: Option<String>,
        /// Ask visitors for a password, which you type now
        #[arg(long)]
        password: bool,
        /// Ask for none any more
        #[arg(long)]
        no_password: bool,
        /// Take it off the web
        #[arg(long)]
        stop: bool,
    },
}

#[derive(Subcommand)]
enum CheckCmd {
    /// One with its program, and what it said when it did not work
    Show { check: String },
    /// Add one from a file of JavaScript with a function `before`, `after` or both
    Add {
        name: String,
        file: PathBuf,
        /// The actions it looks at, such as mail_send; without any, all of them
        #[arg(long = "action", value_name = "TOOL")]
        tools: Vec<String>,
        /// For everyone on the instance (administrators)
        #[arg(long)]
        everyone: bool,
    },
    /// Give it another program or other actions
    Change {
        check: String,
        file: Option<PathBuf>,
        #[arg(long = "action", value_name = "TOOL")]
        tools: Vec<String>,
        /// It looks at every action
        #[arg(long, conflicts_with = "tools")]
        every_action: bool,
    },
    /// Turn one on
    On { check: String },
    /// Turn one off
    Off { check: String },
    /// Run a program on an action that is only imagined: nothing is done
    Try {
        file: PathBuf,
        /// The action, such as mail_send
        #[arg(long = "action", value_name = "TOOL")]
        tool: String,
        /// What it would be given, as JSON
        #[arg(long)]
        args: Option<String>,
        /// What it would bring back, to try `after`
        #[arg(long)]
        result: Option<String>,
    },
    /// Remove one
    Remove {
        check: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum CallCmd {
    /// Leave the one it is in; what was said until then is kept
    Leave {
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum HomeCmd {
    /// Its devices by room, as they are now; the first home without a name
    Show {
        home: Option<String>,
        /// Only those whose name or room has these words
        #[arg(long)]
        search: Option<String>,
        /// Those that are hidden too, for who manages it
        #[arg(long)]
        all: bool,
    },
    /// Command a device
    Press {
        /// Its name, or its id
        device: String,
        /// on, off, open, close, stop, lock, unlock, run, play, pause, a level (40%) or degrees (20.5)
        #[arg(value_name = "WHAT")]
        act: String,
        /// Its home; the first one without it
        #[arg(long, value_name = "HOME")]
        of: Option<String>,
        /// Without asking, for what lets somebody in: a lock, a garage
        #[arg(long)]
        yes: bool,
    },
    /// Make a home, with no system yet
    Add { name: String },
    /// Give one another name
    Rename { home: String, name: String },
    /// Delete one of yours
    Remove {
        home: String,
        #[arg(long)]
        yes: bool,
    },
    /// Leave one that somebody opened to you
    Leave {
        home: String,
        #[arg(long)]
        yes: bool,
    },
    /// Add a system to a home, by the name of your connection to it; without one, those you can add
    Connect {
        #[arg(value_name = "API")]
        api: Option<String>,
        #[arg(long, value_name = "HOME")]
        of: Option<String>,
    },
    /// Take a system off a home
    Disconnect {
        system: String,
        #[arg(long, value_name = "HOME")]
        of: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Give a device another name or another room in its home, or hide it
    Arrange {
        device: String,
        #[arg(long, value_name = "HOME")]
        of: Option<String>,
        /// Empty: its own name again
        #[arg(long)]
        name: Option<String>,
        /// Empty: the room its system says
        #[arg(long)]
        room: Option<String>,
        #[arg(long)]
        hide: bool,
        #[arg(long, conflicts_with = "hide")]
        show: bool,
    },
    /// Open a home to a person or a shared space; without a name, who opens it and who it can be opened to
    Share {
        #[arg(value_name = "PERSON|SPACE")]
        with: Option<String>,
        #[arg(long, value_name = "HOME")]
        of: Option<String>,
        /// What they may do; none closes it to them
        #[arg(long = "as", default_value = "command", value_parser = ["see", "command", "manage", "none"])]
        role: String,
    },
}

#[derive(Subcommand)]
enum PageCmd {
    /// What one holds
    Show { page: String },
    /// Make one
    Add {
        name: String,
        /// What it begins with: blank, day, work, trip, budget, event, project, home or open_source. The last six come
        /// with examples to replace
        #[arg(long)]
        start: Option<String>,
    },
    /// Put something on one: note, table, values, app, agenda, tasks, inbox, automations, clock, ask
    Put {
        page: String,
        kind: String,
        /// What it shows, such as text=Milk, table=Prospects, zone=Asia/Tokyo, city=Lyon, day=2027-07-14, minutes=25,
        /// file=<id> or link="News https://example.com" (one for each); data=guests,start for what widgets share, and
        /// where=City:destination for the rows of a table that match it; for a map, city= once for each place and way=walk;
        /// for a timeline, step="2027-07-14 09:30 Train to Porto" once for each, or table=, when= for its column with the day, what= and
        /// note=, calendar=yes for your events, and coming=yes for only what is to come; for a chart, table=, chart= (bars, stacked,
        /// line, area, pie, donut, radar, funnel, heatmap or scatter), by= for its column, split= for a second one, period=month and
        /// measure=sum:Price, and against= for the numbers across of a scatter; for a video or a sound, file=<id> or url=https://…;
        /// for a site, url=; for code of your own, html=widget.html and outside=yes to let it reach other sites;
        /// for a checklist or a poll, item= once for each line; for habits, item=Read or item=Run:3 for three days of a week;
        /// for turns, text= for what there is to do, item= once for each person ("item=@Nora Lind" for somebody who has an account
        /// here, and is told of their turn), group=page for everyone who can open the page, or group=Home for everyone in that shared space,
        /// every= (day, week, month or done), each=2,
        /// first= for whose turn it is and day= for since when; for an album, folder=<id>;
        /// for news, feed=example.org once for each site; for the conversations of a shared space, space=Home;
        /// for your Home Assistant, device= once for each, by its name or as light.kitchen; for a text that Bragnan keeps up to
        /// date (written), ask= for what to write, every=3h or at=08:00 and on=MO,FR, and cap=1 for the most it may cost in a
        /// month, or automation= for what one of yours last answered; for buttons,
        /// button="Name=page:Trip", run:, ask: or data:guests+1; title= and colour= for its looks
        #[arg(long, value_name = "WHAT=VALUE")]
        with: Vec<String>,
    },
    /// Take something away from one, by its id or its title
    Take {
        page: String,
        #[arg(value_name = "WIDGET")]
        tile: String,
    },
    /// Say that a turn is done, pass it to the one after, or exchange it with somebody. tell and quiet: whether you are
    /// told when it is your turn
    Turn {
        page: String,
        #[arg(value_name = "WIDGET")]
        tile: String,
        #[arg(value_parser = ["done", "skip", "swap", "tell", "quiet"])]
        act: String,
        /// Of swap: who takes it, and gives theirs
        #[arg(long, required_if_eq("act", "swap"))]
        with: Option<String>,
    },
    /// Command a device of your home that a widget shows, as a press on the page does
    Press {
        page: String,
        #[arg(value_name = "WIDGET")]
        tile: String,
        /// Its name, or as Home Assistant calls it: light.kitchen
        device: String,
        /// on, off, open, close, stop, lock, unlock, run, play, pause, a level (40%) or degrees (20.5)
        #[arg(value_name = "WHAT")]
        act: String,
        /// Without asking, for what lets somebody in: a lock, a garage
        #[arg(long)]
        yes: bool,
    },
    /// Tick a line of a checklist or a habit of today, or vote in a poll; --off takes it back
    Tick {
        page: String,
        #[arg(value_name = "WIDGET")]
        tile: String,
        /// Its words, or the first ones
        line: String,
        #[arg(long, conflicts_with_all = ["new", "remove"])]
        off: bool,
        /// Write it as a new line of the checklist
        #[arg(long, conflicts_with = "remove")]
        new: bool,
        /// Take the line away from the checklist
        #[arg(long)]
        remove: bool,
    },
    /// The data that the widgets share: a number of guests, a date, a place; of one page, or all of them
    Data { page: Option<String> },
    /// Change what some data is worth: every widget that uses it follows. With --kind, make it
    Set {
        #[arg(value_name = "DATA")]
        name: String,
        /// 4, 2027-05-01, yes, a city, or cities separated by ; and "" to empty it
        value: Option<String>,
        /// What new data is
        #[arg(long, value_parser = ["number", "text", "date", "choice", "switch", "place", "places"])]
        kind: Option<String>,
        /// Of a number: EUR, km, guests
        #[arg(long)]
        unit: Option<String>,
        #[arg(long)]
        min: Option<f64>,
        #[arg(long)]
        max: Option<f64>,
        /// Of a choice, separated by commas
        #[arg(long, value_delimiter = ',')]
        choices: Vec<String>,
        /// Compute it from other data: "price * guests"; "" to type it again
        #[arg(long, conflicts_with = "value")]
        formula: Option<String>,
        /// Read it in an API you connected, by its name, with --path
        #[arg(long, conflicts_with_all = ["value", "formula"], requires = "path")]
        api: Option<String>,
        /// What is asked there: "/v1/stations/12?units=metric"
        #[arg(long, requires = "api")]
        path: Option<String>,
        /// Where the value is in the answer: /current/level
        #[arg(long, requires = "api", default_value = "", hide_default_value = true)]
        at: String,
        /// Minutes between two readings, while a page of yours shows it
        #[arg(long, requires = "api", default_value_t = 60)]
        every: u32,
        /// Only for this page (one for each); without it, all of them can use it
        #[arg(long, value_name = "PAGE")]
        on: Vec<String>,
    },
    /// Read some data again in its API, now
    Read {
        #[arg(value_name = "DATA")]
        name: String,
    },
    /// Delete some data of pages
    Forget {
        #[arg(value_name = "DATA")]
        name: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// Choose the one that opens when you come to Bragnan; without a page, the home screen does
    First { page: Option<String> },
    /// Put a picture behind one, of Files or ready to use, or none; without one, change how the one there is shown
    Picture {
        page: String,
        /// Its name or its id, or none to take the picture off
        #[arg(value_name = "FILE|none")]
        file: Option<String>,
        /// A photo that comes with Bragnan
        #[arg(long, conflicts_with = "file", value_parser = PossibleValuesParser::new(READY))]
        ready: Option<String>,
        /// How it is placed: it covers the page, is seen whole, or is repeated
        #[arg(long, value_parser = ["fill", "whole", "repeat"])]
        fit: Option<String>,
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        blur: Option<String>,
        /// How much it is covered, so that the words on it are read
        #[arg(long, value_parser = ["light", "medium", "strong"])]
        veil: Option<String>,
    },
    /// What one was before each change, the last one first
    History { page: String },
    /// Put one back as it was before a change: its number in `history`; without it, before the last one
    Back {
        page: String,
        #[arg(default_value_t = 1)]
        change: usize,
    },
    /// Delete one, with what is on it
    Delete {
        page: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// Share one with a person or a shared space; without a name, who sees it and who it can be shared with
    Share {
        page: String,
        #[arg(value_name = "PERSON|SPACE")]
        with: Option<String>,
        /// They may change it too, and not only see it
        #[arg(long)]
        change: bool,
        /// Stop sharing it with them
        #[arg(long, requires = "with", conflicts_with = "change")]
        stop: bool,
    },
    /// Take one that somebody shared with you off your list
    Leave { page: String },
    /// Put one on the web, where anyone who has its address opens it; without one, those that are there
    Web {
        page: Option<String>,
        /// Whether visitors see each change you make to it
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        follow: Option<String>,
        /// Ask visitors for a password, which you type now
        #[arg(long)]
        password: bool,
        /// Ask for none any more
        #[arg(long, conflicts_with = "password")]
        no_password: bool,
        /// Whether search engines may list it
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        listed: Option<String>,
        /// The last day it is there, such as 2027-07-14, or never
        #[arg(long, value_name = "DAY|never")]
        until: Option<String>,
        /// Open it at one of the domains kept for pages, or none for its address on the main one
        #[arg(long, value_name = "NAME|none")]
        domain: Option<String>,
        /// Take it off the web
        #[arg(long)]
        stop: bool,
    },
}

#[derive(Subcommand)]
enum GoalCmd {
    /// Give one: its first turn begins at once
    Add {
        #[arg(required = true)]
        goal: Vec<String>,
        /// How it is known to be reached
        #[arg(long)]
        when: Option<String>,
        /// Turns at most (10 by default)
        #[arg(long)]
        turns: Option<i16>,
    },
    /// What was done for one, turn by turn
    Show { goal: String },
    /// It goes no further for now
    Pause { goal: String },
    /// It goes on, with more turns when they are used up
    Resume { goal: String },
    /// How many turns it may take at most
    Turns { goal: String, turns: i16 },
    /// Give it up
    Stop {
        goal: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// Take one that is over out of the list
    Remove { goal: String },
}

#[derive(Subcommand)]
enum SpaceCmd {
    /// What was said in one, by everybody
    Show { conversation: String },
    /// Ask in a space: all its members read the message and the answer, which has nothing of yours
    Ask {
        space: String,
        #[arg(required = true)]
        words: Vec<String>,
        /// Go on with this conversation, instead of beginning another
        #[arg(long = "in", value_name = "CONVERSATION")]
        within: Option<String>,
        /// Send a file of this computer with it: it goes into the space (can be repeated)
        #[arg(long)]
        file: Vec<PathBuf>,
        /// Do not wait for the answer
        #[arg(long)]
        detach: bool,
    },
    /// Give one another name, for everybody
    Rename { conversation: String, name: Vec<String> },
    /// Be told when somebody else is answered in one
    Tell {
        conversation: String,
        /// Not any longer
        #[arg(long)]
        stop: bool,
    },
    /// Delete one, for everybody
    Delete {
        conversation: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// The automations that answer everybody in a space
    Automations {
        space: String,
        /// Pause this one: who runs the space can, whoever made it, who is told
        #[arg(long, value_name = "AUTOMATION")]
        stop: Option<String>,
        /// Not tell me any more of what this one answers: the others are still told
        #[arg(long, value_name = "AUTOMATION", conflicts_with = "stop")]
        mute: Option<String>,
        /// Tell me of it again
        #[arg(long, value_name = "AUTOMATION", conflicts_with_all = ["stop", "mute"])]
        tell: Option<String>,
        /// Whether my morning brief tells what this one answers
        #[arg(long, value_name = "AUTOMATION", conflicts_with_all = ["stop", "mute", "tell"], requires = "state")]
        brief: Option<String>,
        /// With --brief: `in`, `out`, or `auto` as the brief says for my shared spaces
        #[arg(value_parser = ["in", "out", "auto"], requires = "brief")]
        state: Option<String>,
    },
    /// Who is in a space, and who is invited into it
    Members { space: String },
    /// Invite somebody: by name when they have an account here, or by their email address
    Invite {
        space: String,
        #[arg(required = true)]
        who: Vec<String>,
        /// What they may do there
        #[arg(long = "as", value_name = "ROLE", default_value = "member", value_parser = ["admin", "member", "viewer"])]
        role: String,
        /// Take the invitation of this person back
        #[arg(long)]
        cancel: bool,
    },
    /// The invitations that wait for your answer
    Invitations {
        /// Join this space
        #[arg(long, value_name = "SPACE")]
        accept: Option<String>,
        /// Say no to this one
        #[arg(long, value_name = "SPACE", conflicts_with = "accept")]
        decline: Option<String>,
    },
}

#[derive(Subcommand)]
enum PackCmd {
    /// What one holds: a pack of the list, or a file of this computer
    Show { pack: String },
    /// Add one of the list, or a file of this computer
    Add {
        pack: String,
        /// Only these things of it, by their key (can be repeated)
        #[arg(long, value_name = "KEY")]
        only: Vec<String>,
        /// All that is usual but these (can be repeated)
        #[arg(long, value_name = "KEY", conflicts_with = "only")]
        without: Vec<String>,
        /// Its automations begin at once (never those of a file)
        #[arg(long)]
        start: bool,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// Take away what one brought; what you changed since stays
    Remove {
        pack: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// What you have that could go in a pack
    Parts,
    /// Make one, as a file to give to others
    Make {
        name: String,
        /// Something it holds, by its key in `bragnan packs parts` (can be repeated)
        #[arg(long = "with", value_name = "KEY", required = true)]
        with: Vec<String>,
        /// What it is for
        #[arg(long)]
        about: Option<String>,
        /// Who made it, when it is to be known
        #[arg(long)]
        author: Option<String>,
        /// Where to write it
        #[arg(long, short = 'o', value_name = "PATH")]
        out: Option<PathBuf>,
        /// Even over a file that is there
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum ChatsCmd {
    /// What is answered in a group: everything you write there, or only what mentions your assistant
    Answer { group: String, what: things::Heard },
    /// Tie a group to a shared space: its members are answered there, about that space. Without one: about your own things
    Space {
        group: String,
        /// Its name or its ID: a shared space you are an owner or administrator of
        space: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Disconnect a group: nothing is answered there any more
    Leave {
        group: String,
        #[arg(long)]
        yes: bool,
    },
    /// The topic of your memory a group's topic is about; without one, your assistant finds it each time
    Subject {
        /// Its ID or its name, as `bragnan chats` shows them
        place: String,
        /// One of `bragnan topics`
        topic: Option<String>,
    },
}

#[derive(Subcommand)]
enum SettingsCmd {
    /// Change one: `bragnan settings set timezone here` takes the time zone of this computer
    Set {
        name: String,
        value: String,
        /// With `timezone`: the automations and reminders that go by this zone go by the new one, at the same hour
        #[arg(long, value_name = "ZONE")]
        schedules_from: Option<String>,
    },
    /// How the home screen can be arranged, each drawn
    Layouts {
        /// Only this one
        name: Option<String>,
        /// Those of a phone
        #[arg(long)]
        phone: bool,
        /// Describes what you like: Bragnan says which ones suit you
        #[arg(long, conflicts_with = "name")]
        ask: Option<String>,
        /// Keeps one of your own under this name, or changes it: say what it is made of with --with
        #[arg(long, value_name = "NAME", conflicts_with_all = ["name", "ask", "phone"])]
        keep: Option<String>,
        /// With --keep: a setting and its value, such as list=left (bragnan settings layouts --made lists them)
        #[arg(long, value_name = "SETTING=VALUE", requires = "keep")]
        with: Vec<String>,
        /// What one of your own can be made of
        #[arg(long, conflicts_with_all = ["name", "ask", "phone", "keep"])]
        made: bool,
        /// Deletes one of your own
        #[arg(long, value_name = "NAME", conflicts_with_all = ["name", "ask", "phone", "keep", "made"])]
        delete: Option<String>,
    },
}

#[derive(Subcommand)]
enum AdminCmd {
    /// The settings of the instance, or those with a word
    Settings { words: Vec<String> },
    /// Change one: `bragnan admin set <setting> field=value`; `field=?` asks for it, hidden
    Set {
        setting: String,
        #[arg(required = true)]
        changes: Vec<String>,
    },
    /// Put one back to its default
    Reset {
        setting: String,
        /// Without asking
        #[arg(long)]
        yes: bool,
    },
    /// What the server uses, and everything it works on
    Work {
        /// Stop this one, by the end of its id
        #[arg(long, value_name = "ID")]
        stop: Option<String>,
        /// Only what takes longer than it should
        #[arg(long, conflicts_with = "stop")]
        late: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // `bragnan files | head` ends like any other program, instead of a panic when the pipe closes.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload_as_str().unwrap_or_default();
        if said.starts_with("failed printing to std") {
            std::process::exit(0);
        }
        hook(info);
    }));
    let ended = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("this computer refused to start it")
        .and_then(|runtime| runtime.block_on(run(cli)));
    match ended {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("bragnan: {}", clean(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    }
}

fn with(args: WithArgs) -> talk::With {
    talk::With {
        files: args.files,
        topic: args.topic,
        new: args.new,
        deep: args.deep,
        think: args.think,
        urgent: args.urgent,
        check: args.check,
        fast: args.fast,
        accept: args.accept_all.then_some(true),
        goal: args.goal,
        budget: args.budget,
        minutes: args.minutes,
        model: args.model,
        private: args.private,
        introduction: false,
        edits: None,
        plain: args.plain,
    }
}

/// `$BRAGNAN_TERMINAL_HOME`, else the usual folder for a program's settings.
fn store() -> Result<Store> {
    let folder = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let folder = folder("BRAGNAN_TERMINAL_HOME")
        .or_else(|| folder("XDG_CONFIG_HOME").map(|d| d.join("bragnan")))
        .or_else(|| folder("APPDATA").map(|d| d.join("Bragnan")))
        .or_else(|| folder("HOME").map(|d| d.join(".config/bragnan")))
        .context("no home folder: set BRAGNAN_TERMINAL_HOME")?;
    Ok(Store::new(folder, &TERMINAL))
}

async fn run(cli: Cli) -> Result<u8> {
    let store = store()?;
    let out = Out {
        json: cli.json,
        ink: Ink::here(),
    };
    let command = cli.command.unwrap_or(Cmd::Chat {
        with: WithArgs::default(),
    });
    // What needs no pairing.
    let command = match command {
        Cmd::Computer { action } => return computer::run(&store, action, out).await,
        // The editor says itself that this computer is not paired.
        Cmd::Acp { pair: false } => return acp::serve(&store).await.map(|()| 0),
        Cmd::Acp { pair: true } => return pair_here(&store, None, None, out).await.map(|()| 0),
        other => other,
    };
    match &command {
        Cmd::Pair { link, name } => {
            pair_here(&store, link.as_deref(), name.as_deref(), out).await?;
            return Ok(0);
        }
        Cmd::Places => {
            for (screen, way) in places::PLACES {
                println!("{screen:<28} {}", places::said(*way));
            }
            return Ok(0);
        }
        _ => {}
    }
    let c = &mut Client::open(store.clone())?;
    match command {
        Cmd::Pair { .. } | Cmd::Places | Cmd::Computer { .. } | Cmd::Acp { .. } => {}
        Cmd::Logout => {
            // Signed out here whatever the server says; it is told when it answers.
            let told = c.call(reqwest::Method::POST, "/api/v1/auth/logout", None).await;
            store.forget()?;
            eprintln!("This computer is signed out.");
            if told.is_err() {
                eprintln!("Your Bragnan could not be told: close this session in My Bragnan, Devices.");
            }
        }
        Cmd::Status => {
            let me = c.get("/api/v1/me").await?;
            let session = c.session();
            let said = format!(
                "{}\n{}\nKey {}",
                clean(things::text(&me["user"], "display_name")),
                session.url,
                session.fingerprint
            );
            if out.json {
                println!(
                    "{}",
                    things::json_text(&serde_json::json!({
                        "url": session.url, "fingerprint": session.fingerprint, "user": me["user"],
                    }))
                );
            } else {
                println!("{said}");
            }
        }
        Cmd::Ask {
            words,
            with: args,
            detach,
        } => {
            return talk::once(c, &words.join(" "), &with(args), detach, out).await;
        }
        Cmd::Chat { with: args } => talk::chat(c, &store, with(args), out.ink).await?,
        Cmd::Interpret { from, to, words } => {
            return talk::interpret(c, from.as_deref(), &to, &words.join(" "), out).await;
        }
        Cmd::Topics => talk::topics(c, out).await?,
        Cmd::Instructions(args) => guidance::run(c, args, out).await?,
        Cmd::Requests {
            action,
            search,
            limit,
        } => match action {
            None => things::requests(c, search.as_deref(), limit, out).await?,
            Some(RequestCmd::Topics {
                words,
                sort,
                reverse,
                limit,
            }) => things::topics_asked(c, &words.join(" "), sort, reverse, limit, out).await?,
            Some(RequestCmd::Search { words, limit }) => {
                things::search_requests(c, &some(&words)?, limit, out).await?;
            }
            Some(RequestCmd::Find { words, everywhere }) => {
                let id = things::find_requests(c, &some(&words)?, everywhere).await?;
                return talk::watch(c, &id, false, out).await;
            }
            Some(RequestCmd::Follow { request }) => {
                let id = things::request(c, request.as_deref()).await?;
                return talk::watch(c, &id, true, out).await;
            }
            Some(RequestCmd::Helpers { request, stop }) => {
                things::helpers(c, request.as_deref(), stop, out).await?;
            }
            Some(RequestCmd::Sources { request }) => things::sources(c, request.as_deref(), out).await?,
            Some(RequestCmd::Compare {
                request,
                models,
                keep,
            }) => talk::compare(c, request.as_deref(), &models, keep, out).await?,
            Some(RequestCmd::Share { request, whole, days }) => {
                things::share(c, request.as_deref(), whole, days, out).await?;
            }
            Some(RequestCmd::Links { stop }) => things::shared(c, stop.as_deref(), out).await?,
            Some(RequestCmd::Cancel { request }) => act(c, &request, "cancel", out).await?,
            Some(RequestCmd::Pause { request }) => act(c, &request, "pause", out).await?,
            Some(RequestCmd::Resume { request }) => act(c, &request, "resume", out).await?,
            Some(RequestCmd::Fast { request, off }) => {
                let id = things::request(c, Some(&request)).await?;
                if !things::fast(c, &id, !off).await? {
                    bail!("this request is over");
                }
                let words = if off {
                    "It takes the time it needs."
                } else {
                    "It answers as soon as it can, with what it has found."
                };
                out.done(&serde_json::json!({ "id": id, "fast": !off }), words);
            }
            Some(RequestCmd::Accept { request, off }) => {
                let id = things::request(c, Some(&request)).await?;
                things::accept_all(c, &id, !off).await?;
                let words = if off {
                    "It asks you again before it acts."
                } else {
                    "It acts without asking you in this conversation, but for a few things such as paying."
                };
                out.done(&serde_json::json!({ "id": id, "accept_all": !off }), words);
            }
            Some(RequestCmd::Urgent { request, off }) => {
                things::urgent(c, &request, !off, out).await?;
            }
            Some(RequestCmd::Delete { request, yes }) => {
                things::delete_request(c, &request, yes, out).await?
            }
            Some(RequestCmd::Retry { request, anew }) => {
                let id = things::request(c, request.as_deref()).await?;
                let id = things::retry(c, &id, anew).await?;
                return talk::watch(c, &id, true, out).await;
            }
        },
        Cmd::Private { delete, delete_all } => {
            talk::private_talks(c, delete.as_deref(), delete_all, out).await?
        }
        Cmd::Brief { action } => match action {
            None => brief::show(c, out).await?,
            Some(BriefCmd::Set {
                time,
                days,
                reads,
                words,
                limits,
                gathers,
                spaces,
            }) => {
                let wanted = brief::Wanted {
                    time,
                    days,
                    reads,
                    words,
                    past_limits: limits.map(|l| l == "past"),
                    gathers,
                    spaces: match spaces {
                        Some(said) => Some(spaces::for_brief(c, &said).await?),
                        None => None,
                    },
                };
                brief::set(c, wanted, out).await?
            }
            Some(BriefCmd::Off) => brief::pause(c, true, out).await?,
            Some(BriefCmd::On) => brief::pause(c, false, out).await?,
            Some(BriefCmd::Now) => brief::now(c, out).await?,
            Some(BriefCmd::Remove) => brief::remove(c, out).await?,
        },
        Cmd::Bank { action } => match action {
            None => bank::accounts(c, out).await?,
            Some(BankCmd::Lines {
                words,
                from,
                to,
                account,
                out: went_out,
                came_in,
            }) => {
                let which = bank::Which {
                    words: words.join(" "),
                    from,
                    to,
                    account,
                    way: went_out.then_some("out").or(came_in.then_some("in")),
                };
                bank::lines(c, which, out).await?
            }
            Some(BankCmd::Import {
                file,
                into,
                currency,
                yes,
            }) => bank::import(c, &file, into.as_deref(), currency.as_deref(), yes, out).await?,
            Some(BankCmd::Sync { bank }) => bank::sync(c, &bank, out).await?,
            Some(BankCmd::Remove { bank, yes }) => bank::remove(c, &bank, yes, out).await?,
        },
        Cmd::HealthData { from, to, action } => match action {
            None => health_data::days(c, from.as_deref(), to.as_deref(), out).await?,
            Some(HealthDataCmd::Remove { yes }) => health_data::remove(c, yes, out).await?,
        },
        Cmd::Contacts { action, words } => match action {
            None => contacts::find(c, &words.join(" "), out).await?,
            Some(ContactsCmd::Books) => contacts::books(c, out).await?,
            Some(ContactsCmd::Import { file, into }) => {
                contacts::import(c, &file, into.as_deref(), out).await?
            }
            Some(ContactsCmd::Sync { book }) => contacts::sync(c, &book, out).await?,
            Some(ContactsCmd::Remove { book, yes }) => contacts::remove(c, &book, yes, out).await?,
        },
        Cmd::Inbox { answer } => things::inbox(c, answer, out).await?,
        Cmd::Memory { action } => match action.unwrap_or(MemoryCmd::List { limit: 50 }) {
            MemoryCmd::Search { words } => things::memory_search(c, &some(&words)?, out).await?,
            MemoryCmd::List { limit } => things::memory_list(c, limit, out).await?,
            MemoryCmd::Add { words } => things::remember(c, &some(&words)?, out).await?,
            MemoryCmd::Forget { memory, yes } => things::forget(c, &memory, yes, out).await?,
            MemoryCmd::Found { action } => match action.unwrap_or(FoundCmd::List) {
                FoundCmd::List => things::found(c, out).await?,
                FoundCmd::Now => things::found_now(c, out).await?,
                FoundCmd::Yes { find, text } => {
                    things::found_answer(c, &find, true, text.as_deref(), out).await?
                }
                FoundCmd::No { find } => things::found_answer(c, &find, false, None, out).await?,
                FoundCmd::Undo { find } => things::found_undo(c, &find, out).await?,
            },
            MemoryCmd::Tidy { action } => match action.unwrap_or(TidyCmd::List) {
                TidyCmd::List => things::tidy(c, out).await?,
                TidyCmd::Now => things::tidy_now(c, out).await?,
                TidyCmd::Yes { proposal, text } => {
                    things::tidy_answer(c, &proposal, true, text.as_deref(), out).await?
                }
                TidyCmd::No { proposal } => things::tidy_answer(c, &proposal, false, None, out).await?,
                TidyCmd::Undo { proposal } => things::tidy_undo(c, &proposal, out).await?,
            },
            MemoryCmd::Folders { action } => match action.unwrap_or(FolderCmd::List) {
                FolderCmd::List => things::kept_folders(c, out).await?,
                FolderCmd::Add { drive, path } => {
                    things::keep_folder(c, &drive, path.as_deref(), out).await?
                }
                FolderCmd::Check { folder } => things::check_folder(c, &folder, out).await?,
                FolderCmd::Remove { folder, forget, yes } => {
                    things::remove_folder(c, &folder, forget, yes, out).await?
                }
            },
        },
        Cmd::Files {
            action,
            search,
            folder,
            trash,
        } => match action {
            None => things::files(c, folder.as_deref(), search.as_deref(), trash, out).await?,
            Some(FileCmd::Get { file, to, force }) => {
                things::get(c, &file, to.as_deref(), force, out).await?
            }
            Some(FileCmd::Put { files, folder }) => things::put(c, &files, folder.as_deref(), out).await?,
            Some(FileCmd::Edit { file }) => things::edit(c, &file, out).await?,
            Some(FileCmd::Mv(to)) => {
                things::arrange(c, "move", &to.files, to.folder.as_deref(), to.same_name, out).await?
            }
            Some(FileCmd::Cp(to)) => {
                things::arrange(c, "copy", &to.files, to.folder.as_deref(), to.same_name, out).await?
            }
            Some(FileCmd::Trash { file }) => things::trash(c, &file, out).await?,
            Some(FileCmd::Linked { file }) => notes::linked(c, &file, out).await?,
            Some(FileCmd::Comments { file }) => notes::comments(c, &file, out).await?,
            Some(FileCmd::Comment {
                file,
                text,
                about,
                answers,
            }) => {
                let text = text.join(" ");
                notes::comment(c, &file, &text, about.as_deref(), answers.as_deref(), out).await?
            }
            Some(FileCmd::Settle { comment, open }) => notes::settle(c, &comment, open, out).await?,
        },
        Cmd::Tasks { action, search, all } => match action {
            None => things::tasks(c, search.as_deref(), all, out).await?,
            Some(TaskCmd::Add {
                title,
                due,
                repeat,
                notes,
            }) => {
                let more = [("due", due), ("repeat", repeat), ("notes", notes)];
                things::task_add(c, &title.join(" "), &more, out).await?;
            }
            Some(TaskCmd::Leave { task, on_its_day }) => {
                things::task_leave(c, &task, on_its_day, out).await?
            }
            Some(TaskCmd::Stop { task }) => things::task_stop(c, &task, out).await?,
            Some(TaskCmd::Done { task }) => things::task_state(c, &task, "done", out).await?,
            Some(TaskCmd::Start { task }) => things::task_state(c, &task, "in_progress", out).await?,
            Some(TaskCmd::Reopen { task }) => things::task_state(c, &task, "todo", out).await?,
        },
        Cmd::Automations { action } => match action {
            None => automations::list(c, out).await?,
            Some(AutomationCmd::Show { automation }) => automations::show(c, &automation, out).await?,
            Some(AutomationCmd::Pause { automation }) => {
                automations::pause(c, &automation, true, out).await?;
            }
            Some(AutomationCmd::Resume { automation }) => {
                automations::pause(c, &automation, false, out).await?;
            }
            Some(AutomationCmd::Run { automation }) => automations::run(c, &automation, out).await?,
            Some(AutomationCmd::Later {
                automation,
                action,
                run,
            }) => automations::later(c, &automation, action == "start", run.as_deref(), out).await?,
            Some(AutomationCmd::Approve {
                automation,
                always,
                yes,
            }) => {
                let how = if always {
                    automations::Answer::Always
                } else {
                    automations::Answer::Once
                };
                automations::answer(c, &automation, how, yes, out).await?;
            }
            Some(AutomationCmd::Decline { automation }) => {
                automations::answer(c, &automation, automations::Answer::No, true, out).await?;
            }
            Some(AutomationCmd::Always { automation, state }) => {
                automations::always(c, &automation, state == "on", out).await?;
            }
            Some(AutomationCmd::Limits { automation, state }) => {
                automations::limits(c, &automation, state == "past", out).await?;
            }
            Some(AutomationCmd::Rules {
                automation,
                words,
                none,
            }) => {
                automations::rules(c, &automation, &words, none, out).await?;
            }
            Some(AutomationCmd::Brief { automation, state }) => {
                let told = match state.as_str() {
                    "in" => Some(true),
                    "out" => Some(false),
                    _ => None,
                };
                automations::in_brief(c, &automation, told, out).await?;
            }
            Some(AutomationCmd::Webhook {
                automation,
                from,
                try_it,
                yes,
            }) => match from {
                Some(from) => automations::called_by(c, &automation, &from, yes, out).await?,
                None if try_it => automations::try_webhook(c, &automation, out).await?,
                None => automations::webhook(c, &automation, out).await?,
            },
            Some(AutomationCmd::Ask { automation, words }) => {
                return automations::ask(c, &automation, &words.join(" "), out).await;
            }
        },
        Cmd::Pages { action } => match action {
            None => pages::list(c, out).await?,
            Some(PageCmd::Show { page }) => pages::show(c, &page, out).await?,
            Some(PageCmd::Add { name, start }) => pages::add(c, &name, start.as_deref(), out).await?,
            Some(PageCmd::Put { page, kind, with }) => pages::put(c, &page, &kind, &with, out).await?,
            Some(PageCmd::Take { page, tile }) => pages::take(c, &page, &tile, out).await?,
            Some(PageCmd::Turn {
                page,
                tile,
                act,
                with,
            }) => {
                pages::turn(c, &page, &tile, &act, with.as_deref(), out).await?;
            }
            Some(PageCmd::Press {
                page,
                tile,
                device,
                act,
                yes,
            }) => {
                pages::press(c, &page, &tile, &device, &act, yes, out).await?;
            }
            Some(PageCmd::Tick {
                page,
                tile,
                line,
                off,
                new,
                remove,
            }) => {
                let act = match (new, remove, off) {
                    (true, ..) => pages::Act::New,
                    (_, true, _) => pages::Act::Remove,
                    (.., true) => pages::Act::Off,
                    _ => pages::Act::On,
                };
                pages::tick(c, &page, &tile, &line, act, out).await?;
            }
            Some(PageCmd::Data { page }) => pages::data(c, page.as_deref(), out).await?,
            Some(PageCmd::Set {
                name,
                value,
                kind,
                unit,
                min,
                max,
                choices,
                formula,
                api,
                path,
                at,
                every,
                on,
            }) => {
                let how = pages::Datum {
                    kind,
                    unit,
                    min,
                    max,
                    choices,
                    formula,
                    api: api.zip(path).map(|(name, path)| pages::FromApi {
                        name,
                        path,
                        at,
                        every,
                    }),
                    on,
                };
                pages::set(c, &name, value.as_deref(), how, out).await?
            }
            Some(PageCmd::Read { name }) => pages::read(c, &name, out).await?,
            Some(PageCmd::Forget { name, yes }) => pages::forget(c, &name, yes, out).await?,
            Some(PageCmd::First { page }) => pages::first(c, page.as_deref(), out).await?,
            Some(PageCmd::Picture {
                page,
                file,
                ready,
                fit,
                blur,
                veil,
            }) => {
                let looks = serde_json::json!({
                    "ready": ready,
                    "fit": fit,
                    "blurred": blur.map(|b| b == "on"),
                    "veil": veil,
                });
                pages::picture(c, &page, file.as_deref(), looks, out).await?
            }
            Some(PageCmd::History { page }) => pages::history(c, &page, out).await?,
            Some(PageCmd::Back { page, change }) => pages::back(c, &page, change, out).await?,
            Some(PageCmd::Delete { page, yes }) => pages::delete(c, &page, yes, out).await?,
            Some(PageCmd::Share {
                page,
                with,
                change,
                stop,
            }) => match with {
                None => pages::shares(c, &page, out).await?,
                Some(who) if stop => pages::stop_sharing(c, &page, &who, out).await?,
                Some(who) => pages::share(c, &page, &who, change, out).await?,
            },
            Some(PageCmd::Leave { page }) => pages::leave(c, &page, out).await?,
            Some(PageCmd::Web { page: None, .. }) => pages::on_the_web(c, out).await?,
            Some(PageCmd::Web {
                page: Some(page),
                follow,
                password,
                no_password,
                listed,
                until,
                domain,
                stop,
            }) => {
                let how = pages::Web {
                    follow: follow.map(|f| f == "on"),
                    password,
                    no_password,
                    listed: listed.map(|l| l == "on"),
                    until,
                    domain,
                    stop,
                };
                pages::web(c, &page, how, out).await?;
            }
        },
        Cmd::Home { action } => match action {
            None => homes::list(c, out).await?,
            Some(HomeCmd::Show { home, search, all }) => {
                homes::show(c, home.as_deref(), search.as_deref(), all, out).await?;
            }
            Some(HomeCmd::Press { device, act, of, yes }) => {
                homes::press(c, &device, &act, of.as_deref(), yes, out).await?;
            }
            Some(HomeCmd::Add { name }) => homes::add(c, &name, out).await?,
            Some(HomeCmd::Rename { home, name }) => homes::rename(c, &home, &name, out).await?,
            Some(HomeCmd::Remove { home, yes }) => homes::remove(c, &home, false, yes, out).await?,
            Some(HomeCmd::Leave { home, yes }) => homes::remove(c, &home, true, yes, out).await?,
            Some(HomeCmd::Connect { api, of }) => {
                homes::connect(c, api.as_deref(), of.as_deref(), out).await?;
            }
            Some(HomeCmd::Disconnect { system, of, yes }) => {
                homes::disconnect(c, &system, of.as_deref(), yes, out).await?;
            }
            Some(HomeCmd::Arrange {
                device,
                of,
                name,
                room,
                hide,
                show,
            }) => {
                let shown = homes::Shown {
                    name,
                    room,
                    hidden: if hide { Some(true) } else { show.then_some(false) },
                };
                homes::arrange(c, &device, of.as_deref(), shown, out).await?;
            }
            Some(HomeCmd::Share { with: None, of, .. }) => homes::shares(c, of.as_deref(), out).await?,
            Some(HomeCmd::Share {
                with: Some(with),
                of,
                role,
            }) => homes::share(c, &with, of.as_deref(), &role, out).await?,
        },
        Cmd::Tables { action, search } => match action {
            None => tables::list(c, search.as_deref(), out).await?,
            Some(TableCmd::Show {
                table,
                search,
                view,
                limit,
            }) => {
                let wanted = tables::Wanted {
                    words: search.as_deref(),
                    view: view.as_deref(),
                    limit: limit as usize,
                };
                tables::show(c, &table, wanted, out).await?;
            }
            Some(TableCmd::Add { table, cells, once }) => {
                tables::add(c, &table, &cells, once.as_deref(), out).await?;
            }
            Some(TableCmd::Set { table, row, cells }) => {
                tables::change(c, &table, &row, &cells, out).await?;
            }
            Some(TableCmd::Import {
                file,
                into,
                name,
                sheet,
                compare,
                yes,
            }) => {
                let wanted = tables::Bringing {
                    into: into.as_deref(),
                    name: name.as_deref(),
                    sheet: sheet.as_deref(),
                    compare: compare.as_deref(),
                    yes,
                };
                tables::import(c, &file, wanted, out).await?;
            }
            Some(TableCmd::Export { table, to, force }) => {
                tables::export(c, &table, to.as_deref(), force, out).await?;
            }
            Some(TableCmd::Copies { go_on, stop }) => match (go_on, stop) {
                (Some(one), _) => copies::act(c, &one, "resume", out).await?,
                (_, Some(one)) => copies::act(c, &one, "stop", out).await?,
                _ => copies::list(c, out).await?,
            },
        },
        Cmd::Apps { action } => match action {
            None => apps::list(c, out).await?,
            Some(AppCmd::Web { app: None, .. }) => apps::pages(c, out).await?,
            Some(AppCmd::Web {
                app: Some(app),
                live,
                password,
                no_password,
                stop,
            }) => {
                let how = apps::Web {
                    live: live.map(|l| l == "on"),
                    password,
                    no_password,
                    stop,
                };
                apps::web(c, &app, how, out).await?
            }
        },
        Cmd::Checks { action } => match action {
            None => checks::list(c, out).await?,
            Some(CheckCmd::Show { check }) => checks::show(c, &check, out).await?,
            Some(CheckCmd::Add {
                name,
                file,
                tools,
                everyone,
            }) => checks::add(c, &name, &file, &tools, everyone, out).await?,
            Some(CheckCmd::Change {
                check,
                file,
                tools,
                every_action,
            }) => checks::change(c, &check, file.as_deref(), &tools, every_action, out).await?,
            Some(CheckCmd::On { check }) => checks::turn(c, &check, true, out).await?,
            Some(CheckCmd::Off { check }) => checks::turn(c, &check, false, out).await?,
            Some(CheckCmd::Try {
                file,
                tool,
                args,
                result,
            }) => checks::attempt(c, &file, &tool, args.as_deref(), result.as_deref(), out).await?,
            Some(CheckCmd::Remove { check, yes }) => checks::remove(c, &check, yes, out).await?,
        },
        Cmd::Calls { action } => match action {
            None => calls::list(c, out).await?,
            Some(CallCmd::Leave { yes }) => calls::leave(c, yes, out).await?,
        },
        Cmd::Goals { action } => match action {
            None => goals::list(c, out).await?,
            Some(GoalCmd::Add { goal, when, turns }) => {
                goals::add(c, &goal.join(" "), when.as_deref(), turns, out).await?
            }
            Some(GoalCmd::Show { goal }) => goals::show(c, &goal, out).await?,
            Some(GoalCmd::Pause { goal }) => goals::act(c, &goal, "pause", out).await?,
            Some(GoalCmd::Resume { goal }) => goals::act(c, &goal, "resume", out).await?,
            Some(GoalCmd::Turns { goal, turns }) => goals::turns_of(c, &goal, turns, out).await?,
            Some(GoalCmd::Stop { goal, yes }) => goals::stop(c, &goal, yes, out).await?,
            Some(GoalCmd::Remove { goal }) => goals::remove(c, &goal, out).await?,
        },
        Cmd::Spaces { action, space } => match action {
            None => spaces::list(c, space.as_deref(), out).await?,
            Some(SpaceCmd::Show { conversation }) => spaces::show(c, &conversation, out).await?,
            Some(SpaceCmd::Ask {
                space,
                words,
                within,
                file,
                detach,
            }) => {
                let sent = spaces::Sent {
                    words: words.join(" "),
                    files: file,
                    within,
                    detach,
                };
                return spaces::say(c, &space, sent, out).await;
            }
            Some(SpaceCmd::Rename { conversation, name }) => {
                spaces::rename(c, &conversation, &name.join(" "), out).await?;
            }
            Some(SpaceCmd::Tell { conversation, stop }) => {
                spaces::tell(c, &conversation, !stop, out).await?;
            }
            Some(SpaceCmd::Delete { conversation, yes }) => {
                spaces::delete(c, &conversation, yes, out).await?
            }
            Some(SpaceCmd::Automations {
                space,
                stop,
                mute,
                tell,
                brief,
                state,
            }) => {
                let done = match (&stop, &mute, &tell) {
                    _ if brief.is_some() => {
                        let chosen = match state.as_deref() {
                            Some("in") => Some(true),
                            Some("out") => Some(false),
                            _ => None,
                        };
                        brief.as_deref().map(|one| (one, spaces::Done::Brief(chosen)))
                    }
                    (Some(one), _, _) => Some((one.as_str(), spaces::Done::Stop)),
                    (_, Some(one), _) => Some((one.as_str(), spaces::Done::Tell(false))),
                    (_, _, Some(one)) => Some((one.as_str(), spaces::Done::Tell(true))),
                    _ => None,
                };
                spaces::automations(c, &space, done, out).await?;
            }
            Some(SpaceCmd::Members { space }) => people::members(c, &space, out).await?,
            Some(SpaceCmd::Invite {
                space,
                who,
                role,
                cancel,
            }) => match cancel {
                true => people::take_back(c, &space, &who.join(" "), out).await?,
                false => people::invite(c, &space, &who.join(" "), &role, out).await?,
            },
            Some(SpaceCmd::Invitations { accept, decline }) => {
                let answer = match (&accept, &decline) {
                    (Some(one), _) => Some((one.as_str(), people::Answer::Accept)),
                    (_, Some(one)) => Some((one.as_str(), people::Answer::Decline)),
                    _ => None,
                };
                people::invitations(c, answer, out).await?;
            }
        },
        Cmd::Packs { action } => match action {
            None => packs::list(c, out).await?,
            Some(PackCmd::Show { pack }) => packs::show(c, &pack, out).await?,
            Some(PackCmd::Add {
                pack,
                only,
                without,
                start,
                yes,
            }) => {
                let chosen = packs::Chosen {
                    only,
                    without,
                    start,
                    yes,
                };
                packs::add(c, &pack, chosen, out).await?
            }
            Some(PackCmd::Remove { pack, yes }) => packs::remove(c, &pack, yes, out).await?,
            Some(PackCmd::Parts) => packs::parts(c, out).await?,
            Some(PackCmd::Make {
                name,
                with,
                about,
                author,
                out: to,
                force,
            }) => {
                let new = packs::New {
                    name,
                    about,
                    author,
                    with,
                };
                packs::make(c, new, to.as_deref(), force, out).await?
            }
        },
        Cmd::Chats { action } => match action {
            None => things::chats(c, out).await?,
            Some(ChatsCmd::Answer { group, what }) => things::chat_answer(c, &group, what, out).await?,
            Some(ChatsCmd::Space { group, space, yes }) => {
                things::chat_space(c, &group, space.as_deref(), yes, out).await?;
            }
            Some(ChatsCmd::Leave { group, yes }) => things::chat_leave(c, &group, yes, out).await?,
            Some(ChatsCmd::Subject { place, topic }) => {
                things::chat_subject(c, &place, topic.as_deref(), out).await?;
            }
        },
        Cmd::Settings { action } => match action {
            None => settings::mine(c, out).await?,
            Some(SettingsCmd::Set {
                name,
                value,
                schedules_from,
            }) => match name.as_str() {
                "timezone" => settings::set_zone(c, &value, schedules_from.as_deref(), out).await?,
                _ if schedules_from.is_some() => anyhow::bail!("--schedules-from goes with timezone"),
                _ => settings::set_mine(c, &name, &value, out).await?,
            },
            Some(SettingsCmd::Layouts {
                phone,
                ask: Some(words),
                ..
            }) => {
                let id = layouts::suggest(c, &words, phone).await?;
                return talk::watch(c, &id, false, out).await;
            }
            Some(SettingsCmd::Layouts {
                keep: Some(name),
                with,
                ..
            }) => layouts::keep(c, &name, &with, out).await?,
            Some(SettingsCmd::Layouts {
                delete: Some(name), ..
            }) => layouts::delete(c, &name, out).await?,
            Some(SettingsCmd::Layouts { made: true, .. }) => layouts::made_of(out),
            Some(SettingsCmd::Layouts { name, phone, .. }) => {
                layouts::show(c, name.as_deref(), phone, out).await?;
            }
        },
        Cmd::Versions {
            of,
            summary,
            translate,
        } => match (of, summary, translate) {
            (None, ..) => versions::list(c, out).await?,
            (Some(version), false, false) => {
                let locale = talk::language(c).await?;
                versions::notes(c, &version, &locale, out).await?;
            }
            (Some(version), summary, _) => {
                let wanted = if summary { "summary" } else { "translation" };
                let id = versions::asked(c, &version, wanted).await?;
                return talk::watch(c, &id, true, out).await;
            }
        },
        Cmd::Features { action, search } => match action {
            None => features::list(c, search.as_deref(), out).await?,
            Some(FeatureCmd::On { feature, yes }) => features::turn(c, &feature, true, yes, out).await?,
            Some(FeatureCmd::Off { feature }) => features::turn(c, &feature, false, true, out).await?,
            Some(FeatureCmd::Ask { feature, reason }) => {
                features::ask_for(c, &feature, &reason.join(" "), out).await?;
            }
            Some(FeatureCmd::Hide { feature }) => features::hide(c, &feature, true, out).await?,
            Some(FeatureCmd::Show { feature }) => features::hide(c, &feature, false, out).await?,
        },
        Cmd::Admin { action } => match action {
            AdminCmd::Settings { words } => settings::instance(c, Some(&words.join(" ")), out).await?,
            AdminCmd::Set { setting, changes } => settings::set(c, &setting, &changes, out).await?,
            AdminCmd::Reset { setting, yes } => settings::reset(c, &setting, yes, out).await?,
            AdminCmd::Work { stop, late } => things::server_work(c, stop.as_deref(), late, out).await?,
        },
        Cmd::Api { words, data } => match (api::method(&words[0]), words.as_slice()) {
            (Some(method), [_, path]) if path.starts_with('/') => {
                api::call(c, method, path, data.as_deref()).await?;
            }
            _ if data.is_some() => {
                bail!("to send something, write the method and the path, such as POST /tasks")
            }
            _ => api::find(c, &words, out).await?,
        },
        Cmd::Open { screen } => {
            let url = format!("{}{}", c.site(), places::address(&screen.join(" "))?);
            if !places::open(&url)? {
                println!("{url}");
            }
        }
    }
    Ok(0)
}

fn some(words: &[String]) -> Result<String> {
    let said = words.join(" ");
    if said.trim().is_empty() {
        bail!("write some words");
    }
    Ok(said)
}

async fn act(c: &mut Client, request: &str, what: &str, out: Out) -> Result<()> {
    let id = things::request(c, Some(request)).await?;
    things::act(c, &id, what, out).await
}

/// How this computer calls itself.
fn this_computer() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "My computer".to_owned())
}

/// Trades what the app shows, a link or the address and a code, for a session in `store`.
async fn redeem(store: &Store, said: &str, device: &str, program: &'static Program) -> Result<()> {
    let read = pair::read_link(said);
    let url = pair::address(read.as_ref().map_or(said, |l| &l.url))?;
    let http = http::plain_client(program)?;
    let who = pair::inspect(&http, &url, read.as_ref().and_then(|l| l.fingerprint.as_deref())).await?;
    let code = match read {
        Some(link) => link.code,
        None => {
            eprintln!("{url} has the key\n  {}", clean(&who.fingerprint));
            if !ask::sure("Is it the one the app shows?")? {
                bail!("not paired: this may be another server");
            }
            ask::line("The code: ")?.context("nothing was written")?
        }
    };
    let session = pair::redeem(&http, &url, &code, None, device, &who, program).await?;
    // The session it had is not left open behind.
    if let Ok(mut old) = Client::open(store.clone()) {
        let end = match program.kind {
            "computer" => (reqwest::Method::DELETE, "/api/v1/computer"),
            _ => (reqwest::Method::POST, "/api/v1/auth/logout"),
        };
        old.call(end.0, end.1, None).await.ok();
    }
    store.save(&session)
}

async fn pair_here(store: &Store, link: Option<&str>, name: Option<&str>, out: Out) -> Result<()> {
    let said = match link {
        Some(link) => link.to_owned(),
        None => {
            eprintln!("In the app: My Bragnan, Devices, Pair a device, Terminal.");
            ask::line("The link it shows, or the address of your Bragnan: ")?
                .context("nothing was written")?
        }
    };
    let device = name.map_or_else(|| format!("Terminal, {}", this_computer()), str::to_owned);
    redeem(store, &said, &device, &TERMINAL).await?;
    out.done(
        &serde_json::json!({ "url": store.load()?.url }),
        "Paired. Say something: bragnan",
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_are_well_made() {
        <Cli as clap::CommandFactory>::command().debug_assert();
    }
}
