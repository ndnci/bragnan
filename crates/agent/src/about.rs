//! What Bragnan does, for its assistant (ADR-0111): each feature, what it is for, the address of its
//! screen, and where it stands for this person now. One table, read by the `about_bragnan` tool.
//!
//! Tests keep it whole: every place of the menus and every section of the settings is here or in
//! [`crate::settings_catalog`], and every address is one of the app's.

use bragnan_core::access::{Capabilities, Capability};
use bragnan_core::app_links;
use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};

use crate::feature_requests::{Feature, Here};

/// What a feature needs before it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// Nothing: it is there.
    Nothing,
    /// A feature of the instance that may be off or not set up.
    Feature(Feature),
    /// An account the person connects.
    Account(Account),
    /// Something the instance has or not, known by one of its tools.
    Tool(&'static str),
    /// A chat app an administrator set up, and the person's own chat linked to it.
    ChatApp,
}

/// What a person connects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    Email,
    Calendar,
    Drive,
    Mcp,
    Api,
    Github,
    CardIssuer,
}

/// What this person connected.
#[derive(Debug, Clone, Copy, Default, sqlx::FromRow)]
pub struct Accounts {
    email: bool,
    calendar: bool,
    drive: bool,
    chat: bool,
    mcp: bool,
    api: bool,
    github: bool,
    card_issuer: bool,
}

impl Accounts {
    pub async fn read(tx: &mut Tx) -> Result<Self, Error> {
        sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM mail_accounts) AS email,
                    EXISTS (SELECT 1 FROM calendar_accounts) AS calendar,
                    EXISTS (SELECT 1 FROM drives) AS drive,
                    EXISTS (SELECT 1 FROM chat_links) AS chat,
                    EXISTS (SELECT 1 FROM mcp_servers) AS mcp,
                    EXISTS (SELECT 1 FROM api_connections) AS api,
                    EXISTS (SELECT 1 FROM github_accounts) AS github,
                    EXISTS (SELECT 1 FROM card_issuers) AS card_issuer",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
    }

    fn has(&self, account: Account) -> bool {
        match account {
            Account::Email => self.email,
            Account::Calendar => self.calendar,
            Account::Drive => self.drive,
            Account::Mcp => self.mcp,
            Account::Api => self.api,
            Account::Github => self.github,
            Account::CardIssuer => self.card_issuer,
        }
    }
}

/// Something Bragnan does.
#[derive(Debug, Clone, Copy)]
pub struct Thing {
    pub name: &'static str,
    /// What it does and how it is used, in English, for the model. With the words people use for it.
    pub about: &'static str,
    /// Where it is in the app.
    pub path: &'static str,
    pub needs: Needs,
    /// What the role of the person must allow (ADR-0096).
    pub role: Option<Capability>,
}

const fn thing(name: &'static str, path: &'static str, about: &'static str) -> Thing {
    Thing {
        name,
        about,
        path,
        needs: Needs::Nothing,
        role: None,
    }
}

impl Thing {
    const fn needs(self, needs: Needs) -> Self {
        Self { needs, ..self }
    }

    const fn role(self, role: Capability) -> Self {
        Self {
            role: Some(role),
            ..self
        }
    }
}

#[rustfmt::skip]
pub const THINGS: &[Thing] = &[
    // Conversations.
    thing("Requests and topics", "/", "The sphere: write or speak to Bragnan, attach files, go on with a topic or send as a new one. A request goes on when the page is closed."),
    thing("Every request", "/requests", "All the topics the person asked about, as a table, cards or bubbles, however old; and two ways to find a request: by its words, or by describing it to you. Opened from the cards beside the sphere. You can search them yourself with find_requests."),
    thing("Helpers at work", "/", "When you delegate parts of a request, each helper is a flame around the sphere, or one crown with their number past twelve. Pointing at one says what it does; pressing it, or the number on a phone, opens the window of the helpers: as a network or a table, with the time, tokens and cost of each, and a button to stop one alone while the request goes on."),
    thing("Private requests", "/", "In the menu beside the send button, like a private window of a browser: nothing is remembered, and the conversation deletes itself (a day after its last message, unless administrators chose another time), or at once with Delete now. Until then it has a card of its own look in the list beside the sphere, with the time it has left; a button above the list hides those cards, and administrators can hide them for everyone. It is in no other list and no search. Two ways: with what Bragnan knows of the person, or blank, without anything about them. The person starts one, not you. The provider of the model still receives the messages; what is made or sent at their word stays."),
    thing("Remember nothing for now", "/memory", "A switch in Memory for the whole account: nothing is remembered from any request, and what is written meanwhile is deleted after a day. What is already known is still used."),
    thing("Choice of the model", "/", "In the + menu of the message box: the model for one message or for all of them, when administrators allow it."),
    thing("Deep research", "/", "A long search over many sources with a written report and its sources. In the + menu of the message box, or started by you.").role(Capability::DeepResearch),
    thing("Answers with charts, tables, maps and forms", "/", "Answers show interactive views, ask questions with choices and forms; they can be read in full screen."),
    thing("Answers that stay up to date with an API", "/account/apis", "A table, a chart, figures or cards of an answer can read an API the person connected, and be read again when they open the answer, or every so often while it is on screen: the gear of the view says how. A button or a form of an answer can send to one: the person presses it, never you, and is told where it goes the first time. The key never leaves the server. You write them with view_help `live`."),
    thing("Activity", "/activity", "Everything done, live and past: each step, the approvals, the cost of a request."),
    thing("Inbox", "/inbox", "Notifications, answers of automations and approvals waiting."),
    // The web and code.
    thing("Web search", "/admin/services", "Searches the web for current information through a search service: SearXNG on this server, Brave, Tavily, Exa or Kagi.").needs(Needs::Feature(Feature::Search)),
    thing("Reading web pages", "/account/permissions", "Reads the page at an address, and scientific papers. Works without a search service.").role(Capability::Browser),
    thing("Browser", "/admin/instance", "A real browser to open pages, fill forms, sign in and buy, with the person watching and able to take over.").needs(Needs::Feature(Feature::Browser)).role(Capability::Browser),
    thing("Running programs", "/admin/instance", "The code sandbox: calculations, file conversions, charts, scripts, away from the server.").needs(Needs::Feature(Feature::Code)).role(Capability::Code),
    thing("Programs that reach the internet", "/admin/instance", "Programs of the sandbox can call websites and services.").needs(Needs::Feature(Feature::Internet)).role(Capability::CodeOnline),
    thing("Workshop", "/account/workshop", "A Linux home where software is installed and kept between requests, with snapshots.").needs(Needs::Feature(Feature::Workshop)).role(Capability::Workshop),
    thing("Science kits", "/admin/kits", "Software for everyone's workshop: data, R, CAD and 3D parts, simulation (OpenFOAM), chemistry, biology, maps, LaTeX. Administrators install each one; ask for one with request_feature `kit`.").needs(Needs::Feature(Feature::Workshop)).role(Capability::Workshop),
    thing("Training", "/account/training", "Models of the person's own, trained by train_model on a table (CSV) of their Files to foresee one of its columns: who leaves, a price, a duration. Measured on rows kept aside and compared with a guess; the result is an ONNX file. Needs the workshop and its machine learning kit.").needs(Needs::Feature(Feature::Workshop)).role(Capability::Workshop),
    thing("Robots in a simulation", "/account/training", "A simulated robot learns by trying (reinforcement learning) to balance a pole, swim, run, hop or walk, for 5 to 45 minutes on this server. train_robot starts it; its page shows how it progresses, what it is worth and one of its tries in 3D. It needs the workshop and the simulation kit. No real robot is driven.").needs(Needs::Tool("train_robot")).role(Capability::Workshop),
    thing("Small models taught a task", "/account/training", "A small model that does one precise task always the same way (a tone, a format, sorting messages). teach_model has examples written; the person reads them and sends them to a training service, Together AI or a LocalAI of the administrator, set up in Administration, Connected services. It may cost money: the person gives a limit first.").needs(Needs::Tool("teach_model")).role(Capability::OwnModels),
    thing("First conversation", "/", "For someone who does not know where to begin: the button under the greeting, as long as they have no topic (`/start` in the terminal's chat). Bragnan asks a few short questions, says what it understood, saves it once they agree, puts what identifies them on their own card in Memory, People, and offers what to start with. Later, they only have to say it: get to know me."),
    // What is kept.
    thing("Files", "/files", "Folders, versions, trash, favourites, automatic sorting, links to share a file. Text files (notes, Markdown, code, .env) are edited in place."),
    thing("Storage", "/account/storage", "How much of their space the person's files take. Administrators choose where everyone's files are kept in Administration, File storage."),
    thing("Memory", "/memory", "What Bragnan remembers, topics, people, documents and the graph of knowledge. All of it can be read, corrected and deleted."),
    thing("Vault", "/vault", "Passwords, keys and cards, encrypted. Bragnan uses them without seeing them. Import from other password managers."),
    thing("Payments and virtual cards", "/vault/payments", "Purchase rules and spending limits, and virtual cards made for one purchase with a card issuer.").needs(Needs::Account(Account::CardIssuer)).role(Capability::Payments),
    // Getting things done.
    thing("Tasks and reminders", "/tasks", "Tasks, lists, a board, due dates, reminders."),
    thing("Calendar", "/calendar", "The events of connected calendars (Google, Outlook, CalDAV, an ICS link) with the tasks due.").needs(Needs::Account(Account::Calendar)),
    thing("Automations", "/automations", "Work done on a schedule or on an event (an email, a file, a webhook): a watch on a price, a weekly report. Some run a small program and wake you only when needed.").role(Capability::Automations),
    thing("Skills", "/skills", "Procedures you follow, written by the person, learned from requests, or taken from the catalog."),
    thing("Requests filed by themselves", "/account/agent", "Each request joins the topic it is about, or opens one, and the bubble says so with a button to undo it. The person can prefer to be asked first, or to file everything themselves."),
    thing("Learning from corrections", "/account/agent", "What the person corrects by hand teaches you: a request moved to another topic, a file you made put in another folder, a task you created with another list, label or priority, an email draft rewritten before it was sent. Two corrections that agree are a habit. What they always approve, and the messages they never open, are only proposed: they answer once, on this screen or above the notifications. The screen lists what was learned, where each line can be removed, and has a switch for all of it and one for each (settings corrections and corrections_topics, _files, _tasks, _notifications, _drafts; corrections_approvals is changed on that screen only). Private requests teach nothing."),
    thing("Settings you propose", "/inbox", "When something off, not set up or set too low is in the way, you show a card with the setting filled in (`propose_setting`), which the person accepts, or sends to their administrators. What people ask of an administrator waits in the inbox, with the same card."),
    thing("Learning from requests", "/skills/learned", "What worked in a difficult request becomes a skill, which the person can undo."),
    thing("Apps", "/apps", "Apps inside Bragnan: from the catalog, written by you on request, or made from an answer that has settings, quantities or an API (the button at the top of the answer, or app_from_answer), then published. An app that needs an API goes through a connection the person chooses with Configure on the screen of the app, or that you choose (app_page_connect)."),
    thing("Images, videos, music and speech", "/account/models", "Creates images, videos, music, sounds and speech with the services connected in Models.").role(Capability::Media),
    // Accounts.
    thing("Email", "/account/email", "Reads, sorts, drafts and sends email from the person's accounts.").needs(Needs::Account(Account::Email)).role(Capability::Connect),
    thing("Own email addresses", "/account/addresses", "Addresses on this server's own domain: a main one, aliases, temporary ones.").needs(Needs::Tool("addresses_send")).role(Capability::Connect),
    thing("Drives", "/account/drives", "Google Drive, OneDrive, Dropbox, Nextcloud, S3 and others, beside Files.").needs(Needs::Account(Account::Drive)).role(Capability::Connect),
    thing("GitHub", "/account/github", "Issues, pull requests and code of the person's repositories.").needs(Needs::Account(Account::Github)).role(Capability::Connect),
    thing("API connections", "/account/apis", "Any REST or GraphQL service with its key in the vault: Notion, Linear, Stripe and others.").needs(Needs::Account(Account::Api)).role(Capability::Connect),
    thing("MCP servers", "/account/mcp", "Tools of other programs through the Model Context Protocol.").needs(Needs::Account(Account::Mcp)).role(Capability::Connect),
    thing("Chat apps", "/account/chats", "Talk to Bragnan from Telegram, WhatsApp, Discord, Slack, Signal, Matrix, Teams, SMS and others, and get notifications there.").needs(Needs::ChatApp),
    // Other ways in.
    thing("Phone app and browser extension", "/account/sessions", "Paired with a code: the phone for messages, files and approvals, the extension for the page being read."),
    thing("Voice", "/account/voice", "Speak instead of typing, answers read aloud, a hands-free conversation. The voice service runs on this server.").needs(Needs::Feature(Feature::Voice)),
    thing("Terminal", "/account/sessions", "`bragnan` on the person's own computer (Linux, macOS), paired with a code: talk, `bragnan ask` with what a pipe gives, approvals, files (`bragnan files edit` opens their editor), tasks, memory, their settings and, for administrators, those of the instance (`bragnan admin set`). `bragnan places` says what does the same as each screen, `bragnan api` reaches all the rest. Guide: Bragnan in a terminal."),
    thing("API and server commands", "/account/security", "API tokens let a program use Bragnan as the person; another `bragnan`, inside the server's container, administers the server."),
    thing("Notifications", "/account/notifications", "On browsers and phones, by email or in a chat app, with quiet hours and a daily digest."),
    // Everyone.
    thing("Shared spaces", "/account/people", "Workspaces shared with other people of this Bragnan: files, tasks, knowledge."),
    thing("Support", "/account/support", "Where people get help with Bragnan itself: its Discord to ask and talk, its GitHub issues for a bug or an idea."),
    thing("What Bragnan may do alone", "/account/permissions", "What it does, asks first or never does, action by action, and the stop button."),
    thing("Spending limits", "/account/budgets", "Limits by day or month, with the use so far."),
    thing("Statistics", "/stats", "Tokens, costs and requests over time, by model."),
    thing("Import from another assistant", "/account/import", "Brings memories, conversations, automations (paused), tasks, skills, files and keys of another assistant, shows them before, counts them after, and keeps the original archive."),
    thing("Health", "/health", "The state of the server and of each part, and what to do when one is wrong. What Bragnan tried several times and gave up is there, with a button to try it again."),
    // Administration.
    thing("Roles", "/admin/roles", "What each person may do here: the roles, and who has which.").role(Capability::Roles),
    thing("Apps for everyone", "/admin/apps", "Which apps people may install, and those everybody has.").role(Capability::Apps),
    thing("The server's GitHub app", "/admin/github-app", "Lets people connect their GitHub account to Bragnan.").role(Capability::Connections),
    thing("Administration", "/admin", "Accounts, roles, shared models, limits, the server's parts.").role(Capability::Server),
    thing("How free Bragnan is", "/admin/autonomy", "Careful, free for administrators, or free: what it does without asking, for whom, and what always asks.").role(Capability::Features),
    thing("Models on this server", "/admin/local-models", "Installs, downloads and removes models that run on this server, without a provider.").role(Capability::Models),
    thing("Backups and optional parts", "/admin/server", "Backups now or every night and which ones are kept, antivirus, voice, code sandbox, email addresses, restarting Bragnan or the server itself. Only a person can restart either, from that screen.").role(Capability::Server),
    thing("Server activity", "/admin/work", "What the server uses (processor, memory, disk, graphics cards, each part) and everything it works on, for everybody, with what takes longer than it should; only a person can stop something, from that screen.").role(Capability::Server),
    thing("Updates", "/admin/updates", "New versions, what they change, installing one; which ones install themselves, and at what time.").role(Capability::Server),
    thing("Domains and proxies", "/admin/network", "Which proxies are trusted for the visitors' addresses (Cloudflare is recognised), and what private servers may be reached.").role(Capability::Server),
];

/// Where a feature stands for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Ready,
    /// Off or not set up on this instance: asked for with `request_feature`.
    Off(Feature),
    /// Nothing of theirs is connected.
    NotConnected,
    /// This instance does not have it.
    Absent,
    /// Their role does not allow it.
    NotAllowed,
}

/// What is needed to say where everything stands.
pub struct Person<'a> {
    pub here: &'a Here,
    pub accounts: Accounts,
    pub has: Capabilities,
    /// Every tool of the instance.
    pub tools: &'a [&'static str],
}

impl Person<'_> {
    pub fn state(&self, t: &Thing) -> State {
        if t.role.is_some_and(|c| !self.has.has(c)) {
            return State::NotAllowed;
        }
        match t.needs {
            Needs::Nothing => State::Ready,
            Needs::Feature(f) if f.is_on(self.here) => State::Ready,
            // Without the sandbox, nothing of it can be asked for but the sandbox itself.
            Needs::Feature(f) if f.in_sandbox() && !self.here.sandbox => State::Off(Feature::Code),
            Needs::Feature(f) => State::Off(f),
            Needs::Account(a) if self.accounts.has(a) => State::Ready,
            Needs::Account(_) => State::NotConnected,
            Needs::Tool(name) if self.tools.contains(&name) => State::Ready,
            Needs::Tool(_) => State::Absent,
            Needs::ChatApp if self.accounts.chat => State::Ready,
            Needs::ChatApp if self.here.setup.chat_apps.is_empty() => State::Off(Feature::ChatApp),
            Needs::ChatApp => State::NotConnected,
        }
    }

    /// One feature, for the model. `whole`: with what it is for.
    pub fn line(&self, t: &Thing, whole: bool) -> String {
        let admin = |f: Feature| self.has.has(f.capability());
        let state = match self.state(t) {
            State::Ready => "ready".to_owned(),
            State::Off(f) => match f.set_up_in() {
                Some((_, path)) if admin(f) => {
                    format!("not set up; the person can do it, on [its screen]({path})")
                }
                Some(_) => format!(
                    "not set up; ask the administrators for it with request_feature `{}`",
                    f.as_str()
                ),
                None => format!("off; ask for it with request_feature `{}`", f.as_str()),
            },
            State::NotConnected => match t.needs {
                Needs::ChatApp => format!(
                    "this person linked no chat yet ({} available here)",
                    self.here.setup.chat_apps.join(", ")
                ),
                _ => "the person has connected nothing yet; they do it on its screen".to_owned(),
            },
            State::Absent => "this instance does not have it; an administrator installs it".to_owned(),
            State::NotAllowed => "this person's role does not allow it; administrators set roles".to_owned(),
        };
        // An address their role does not open is no use to them.
        let place = if known_to(t.path, self.has) {
            format!(" [{}]({}).", t.name, t.path)
        } else {
            String::new()
        };
        if whole {
            format!("- {}: {} State: {state}.{place}", t.name, t.about)
        } else {
            format!("- {}: {state}.{place}", t.name)
        }
    }
}

/// Whether the role of a person opens the screen at `path`.
fn known_to(path: &str, has: Capabilities) -> bool {
    if path == "/admin" {
        return has.any_administration();
    }
    app_links::sections()
        .find(|(_, p)| *p == path)
        .and_then(|(id, _)| crate::settings_catalog::needs(id))
        .is_none_or(|c| has.has(c))
}

/// The features that `query` names, best first; none when no word of it is known.
pub fn find(query: &str) -> Vec<&'static Thing> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2)
        .map(str::to_lowercase)
        .collect();
    let mut found: Vec<(usize, &Thing)> = THINGS
        .iter()
        .map(|t| {
            let (name, about) = (t.name.to_lowercase(), t.about.to_lowercase());
            let score = words
                .iter()
                // "calendars" finds "calendar".
                .map(|w| w.strip_suffix('s').unwrap_or(w))
                .map(|w| 3 * usize::from(name.contains(w)) + usize::from(about.contains(w)))
                .sum();
            (score, t)
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    found.into_iter().map(|(_, t)| t).take(MOST).collect()
}

/// Features described in one answer.
const MOST: usize = 8;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::feature_requests::Setup;
    use crate::sandbox_features::Features;

    #[test]
    fn every_address_is_one_of_the_app() {
        for t in THINGS {
            assert!(
                app_links::known(t.path) || t.path == "/admin",
                "{}: {}",
                t.name,
                t.path
            );
        }
    }

    /// The rule "everything everywhere" (AGENTS.md): a new place of the app is one the assistant knows.
    #[test]
    fn every_place_of_the_app_is_known_to_the_assistant() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/app-routes.json")).unwrap();
        let known = |path: &str| {
            THINGS.iter().any(|t| t.path == path)
                || app_links::sections().any(|(id, p)| {
                    p == path && crate::settings_catalog::CATALOG.iter().any(|s| s.section == id)
                })
        };
        let mut missing = Vec::new();
        for path in contract["paths"].as_array().unwrap() {
            let path = path.as_str().unwrap();
            let parts = path.split('/').filter(|p| !p.is_empty()).count();
            let section = path.starts_with("/account/") || path.starts_with("/admin/");
            let first = match (section, parts) {
                (true, 2) | (false, 0 | 1) => path,
                _ => continue,
            };
            // Where the account's sections start, and the pages before signing in.
            if ["/account", "/login", "/setup", "/invite", "/import"].contains(&first) {
                continue;
            }
            if !known(first) {
                missing.push(first);
            }
        }
        assert!(
            missing.is_empty(),
            "missing in crates/agent/src/about.rs or settings_catalog.rs: {missing:?}"
        );
    }

    #[test]
    fn a_feature_says_where_it_stands_for_the_person() {
        let here = Here {
            features: Features::default(),
            sandbox: true,
            setup: Setup::default(),
        };
        let member: Capabilities = [Capability::Browser, Capability::Code].into_iter().collect();
        let person = |has| Person {
            here: &here,
            accounts: Accounts::default(),
            has,
            tools: &[],
        };
        let of = |name: &str| THINGS.iter().find(|t| t.name == name).unwrap();
        let p = person(member);
        assert_eq!(p.state(of("Files")), State::Ready);
        assert_eq!(p.state(of("Running programs")), State::Ready);
        assert_eq!(p.state(of("Web search")), State::Off(Feature::Search));
        assert_eq!(p.state(of("Browser")), State::Off(Feature::Browser));
        assert_eq!(p.state(of("Calendar")), State::NotConnected);
        assert_eq!(p.state(of("Own email addresses")), State::NotAllowed);
        assert_eq!(p.state(of("Updates")), State::NotAllowed);
        // A member asks; who can set it up gets the way.
        let line = p.line(of("Web search"), false);
        assert!(
            line.contains("request_feature `search`") && !line.contains("/admin"),
            "{line}"
        );
        let admin: Capabilities = Capability::ALL.iter().copied().collect();
        let line = person(admin).line(of("Web search"), true);
        assert!(line.contains("(/admin/services)"), "{line}");
    }

    #[test]
    fn a_search_finds_features_by_the_words_people_use() {
        assert_eq!(find("calendars").first().unwrap().name, "Calendar");
        assert_eq!(find("search the web").first().unwrap().name, "Web search");
        assert!(find("telegram").iter().any(|t| t.name == "Chat apps"));
        assert!(find("zzz").is_empty());
    }
}
