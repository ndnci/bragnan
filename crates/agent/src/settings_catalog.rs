//! The settings catalog (ADR-0040): the settings a person can ask about in the chat, where each
//! one is in the app and, for comfort settings, how to read and change it. The `find_settings`
//! and `change_setting` tools use it. Changes go through the same functions as the
//! screens, with the same checks.
//!
//! Settings that guard the account or other people are listed so Bragnan can say where they are,
//! but never change from the chat ([`Kind::ScreenOnly`]): tool permissions and the kill switch,
//! sign-in (password, two-step sign-in, passkeys, sessions, API tokens), model providers and
//! their keys, spending limits, connected accounts and everything an administrator sets. What the
//! model writes never widens what it may do (ADR-0009).

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::{accents, layouts};
use bragnan_db::{Db, Scope, db_err};
use bragnan_identity::preferences::{
    HEADER_ITEMS, HEADER_WORKSPACE, PreferencesUpdate, URGENT, USUAL_THINKING, header_item,
};
use bragnan_identity::profile::{self, ProfileUpdate};
use bragnan_identity::validate;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::browser_recording::{self, Recording};
use crate::browser_sites;
use crate::lookup;
use crate::voice;

/// What a setting holds, and how the chat may change it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    /// Free text, from 1 to `max` characters.
    Text { min: usize, max: usize },
    /// One of `values`.
    Choice { values: &'static [&'static str] },
    /// On or off.
    Toggle,
    /// A number from `min` to `max`; whole numbers only with `whole`.
    Number { min: f64, max: f64, whole: bool },
    /// An IANA time zone, such as `Europe/Paris`.
    TimeZone,
    /// A daily span `HH:MM-HH:MM` in the person's time zone, or `off`.
    Hours,
    /// Rows of the avatar's menu, separated by commas, or `none`.
    Shortcuts,
    /// One of the person's pages, by its name or id, or `none`.
    Page,
    /// Changed on its screen by the person, never from the chat.
    ScreenOnly,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Setting {
    pub id: &'static str,
    /// The Settings section that shows it (`settings` subject, `settingsTabs` in the web app).
    pub section: &'static str,
    /// Path of its label in the web app's messages.
    pub label: &'static str,
    /// What it does, in English, for the model.
    pub about: &'static str,
    pub kind: Kind,
}

const fn setting(
    id: &'static str,
    section: &'static str,
    label: &'static str,
    about: &'static str,
    kind: Kind,
) -> Setting {
    Setting {
        id,
        section,
        label,
        about,
        kind,
    }
}

const TOGGLE: Kind = Kind::Toggle;
const SCREEN: Kind = Kind::ScreenOnly;

#[rustfmt::skip]
pub const CATALOG: &[Setting] = &[
    // Profile.
    setting("first_name", "general", "settings.firstName", "The name Bragnan calls the person by.", Kind::Text { min: 1, max: 120 }),
    setting("last_name", "general", "settings.lastName", "The person's last name; empty for none.", Kind::Text { min: 0, max: 120 }),
    setting("language", "general", "settings.language", "Language of the app and of Bragnan's answers.", Kind::Choice { values: validate::LOCALES }),
    setting("theme", "general", "settings.theme", "Light or dark appearance, or the system's.", Kind::Choice { values: validate::THEMES }),
    setting("hologram", "home", "settings.hologram.label", "The sphere projects a small animation of what Bragnan is doing above it, while it works.", TOGGLE),
    setting("right_click", "general", "settings.rightClick.label", "A right-click in a browser opens the menu of Bragnan, with what can be done with the thing under the pointer. Off: the menu of the browser opens everywhere. With Shift held, the browser's always opens.", TOGGLE),
    setting("layout", "home", "settings.layout.label", "How the home screen is arranged in a browser. instance: as the administrators chose for who chooses nothing. presence: the sphere, and one answer at a time. presence-thread: the sphere, and under it every exchange of the topic, one after the other, as in a messaging app. presence-wide: on a wide screen, the sphere and what it is doing on the left, a large answer on the right. classic: the requests in a column on the left, the conversation as a thread, no sphere. workbench: the requests, the conversation, and on the right the live view with the answer under it. focus: one large answer and nothing else, the requests behind a button.", Kind::Choice { values: layouts::CHOICES }),
    setting("layout_phone", "home", "settings.layout.phoneLabel", "How the home screen is arranged on a phone: in the phone app, and in the browser of a phone. same: as on a wide screen, in the room there is. presence: the sphere, and one answer at a time. presence-thread: a conversation as in a messaging app, with a small sphere at the top. classic: the same without the sphere. focus: one answer at a time, over the whole screen; a swipe goes to the other questions of the topic.", Kind::Choice { values: layouts::PHONES }),
    setting("first_page", "home", "pages.first.label", "What opens when the person comes to Bragnan, in a browser and in the phone app: one of their pages, by its name, or `none` for the ordinary home screen, which stays one press away. A page that is deleted, or no longer shown to them, gives way to the home screen.", Kind::Page),
    setting("accent", "general", "settings.accent.label", "The colour of the interface: buttons, links, what is chosen, the sphere and its threads, in browsers, on the phone and on the computer. instance: as the administrators chose for who chooses nothing. The colours of what is done, needs care or failed never change.", Kind::Choice { values: accents::CHOICES }),
    setting("sphere", "home", "settings.layout.sphere.label", "Whether the sphere is on the home screen. layout: as the arrangement has it. on: also in those without it, a small one. off: never; the menu it opens is in the menu of the avatar.", Kind::Choice { values: layouts::SPHERE }),
    setting("corrections", "agent", "corrections.all.label", "What the person corrects by hand (such as moving a request to another topic) teaches Bragnan to do it right the next time. Off: nothing is learned from it, and nothing learned from it is used.", TOGGLE),
    setting("corrections_topics", "agent", "corrections.topics.label", "The topics the person chooses for their requests teach Bragnan where the next ones go (needs corrections). The list of what was learned, where each line can be removed, is on the same screen.", TOGGLE),
    setting("corrections_files", "agent", "corrections.files.label", "Where the person puts the files Bragnan made teaches it where the next ones like them go (needs corrections).", TOGGLE),
    setting("corrections_tasks", "agent", "corrections.tasks.label", "What the person changes in the tasks Bragnan created (list, labels, priority) teaches it how to create the next ones like them (needs corrections).", TOGGLE),
    setting("corrections_approvals", "agent", "corrections.approvals.label", "When the person approves the same tool each time, Bragnan proposes once to stop asking for it; it never stops by itself (needs corrections).", SCREEN),
    setting("corrections_notifications", "agent", "corrections.notifications.label", "When the person removes the messages of a kind without opening them, Bragnan proposes once to stop sending them by push, email and chat; it never stops by itself (needs corrections).", TOGGLE),
    setting("corrections_drafts", "agent", "corrections.drafts.label", "How the person rewrites an email draft before sending it teaches Bragnan how to write the next ones: it compares the draft with the sent email (needs corrections).", TOGGLE),
    setting("corrections_limits", "agent", "corrections.limits.label", "When the same limit of the instance keeps stopping the person's requests, Bragnan proposes a better value once, or to ask an administrator for it; it never changes it by itself (needs corrections).", TOGGLE),
    setting("requests_go_on", "agent", "goOnAlone.label", "How many times one request goes on by itself when it reaches a limit of the instance (steps, actions, tokens, time), instead of waiting for the person. Each time it may use as much again, so it can cost more; the budgets and the time the person gave still stop it. off: it waits for them each time.", Kind::Choice { values: &["off", "1", "2", "3", "5", "10"] }),
    setting("tasks_alone", "agent", "tasksAlone.label", "Bragnan begins by itself the tasks the person leaves to it, one at a time. Off: they are only marked “For Bragnan”, and it does one when they ask.", TOGGLE),
    setting("advice", "agent", "advice.setting.label", "Bragnan proposes what the person could have chosen, with a button: thinking longer, asking other models or making what they ask again and again come by itself under an answer, and letting a request that their words call urgent go before the others. Nothing happens until they press; five in a row left alone, and it stops for a month.", TOGGLE),
    setting("usual_thinking", "agent", "usual.thinking", "How much every new request of the person thinks before it answers, unless they choose otherwise for it. auto: as the model does by itself. quick: less, at once. deep: more, slower, and it costs more.", Kind::Choice { values: &USUAL_THINKING }),
    setting("usual_research", "agent", "usual.research", "Every new request of the person is a deep research, unless they take it away for one of them: many more steps and sources, much slower and much dearer, even for a small question. Say so before you turn it on.", TOGGLE),
    setting("usual_check", "agent", "usual.check", "Every new request of the person checks its answer against what was asked before it gives it, unless they take it away for one of them. It takes longer and costs a little more.", TOGGLE),
    setting("usual_fast", "agent", "usual.fast", "Every new request of the person gives a quick answer, unless they take it away for one of them: no deep research, no helper, a few searches at most, and an answer with what it has after a few minutes. Less is checked.", TOGGLE),
    setting("usual_accept_all", "agent", "usual.accept", "In every new conversation, you stop asking before you act, but for a few things such as paying. It changes what you may do without the person: only they choose it, on its screen.", SCREEN),
    setting("usual_limits", "agent", "usual.limits", "The budget and the time every new request of the person has, unless they give one another.", SCREEN),
    setting("urgent", "agent", "urgent.setting.label", "Which of the person's other requests stop while one they marked as urgent works; they go on by themselves after it. all: every one of them. needed: as few as it takes for the urgent one to start at once. off: no request can be marked as urgent.", Kind::Choice { values: &URGENT }),
    setting("requests_together", "agent", "together.setting.label", "The person's requests work together: you see the others, tell one what it needs, wait for the result of another and hand work over to a new one. Off, each works alone.", TOGGLE),
    setting("helpers_talk", "agent", "together.setting.helpers", "The helpers of one request tell each other what they find while they work. Off, each helper only knows which parts the others have.", TOGGLE),
    setting("automation_care", "agent", "automationCare.label", "Bragnan looks after the person's automations: after a few runs it proposes a better request or a calmer schedule, and it writes a corrected version of a program that keeps failing. Nothing changes before they accept.", TOGGLE),
    setting("tested_code", "agent", "testedCode.label", "Code you write to be kept (a program, an app, a script or a project) is given with its tests, which you run before you say that it works. Off, you may still write some.", TOGGLE),
    setting("sort_files", "agent", "files.tidy.label", "The files you make go to a folder of their own, and those the person sends with a message to another, instead of the top of Files. The person's sorting rules and what they taught by moving files come first; they can rename both folders. Only in their own space. Off: these files stay at the top. It is also in Files, Sorting, with a button that puts away those already there.", TOGGLE),
    setting("memory_tidy", "agent", "memory.tidySetting.label", "What Bragnan does when it looks over the memory at night: `propose`: the person answers each proposal; `apply`: memories that say the same are put together at once, and this can be undone; `off`: nothing. Nothing is ever forgotten without the person.", Kind::Choice { values: &bragnan_identity::preferences::MEMORY_TIDY }),
    setting("memory_tidy_every", "agent", "memory.tidySetting.every", "How often the memory is looked over: each `day`, `week` or `month`, at night.", Kind::Choice { values: &bragnan_identity::preferences::MEMORY_TIDY_EVERY }),
    setting("memory_reread", "agent", "memory.reread.label", "At night Bragnan reads again what the person wrote during the day, for what is worth remembering and was not noted: `apply`: it is kept at once, and can be taken back for 30 days (what is most private always waits for an answer); `propose`: the person answers each one; `off`: nothing is read again. Private conversations never are. What was found is in Memory.", Kind::Choice { values: &bragnan_identity::preferences::MEMORY_REREAD }),
    setting("memory_daily", "agent", "memory.reread.daily", "The most the memory may spend by itself in a day (reading the day again, tidying), in hundredths of the currency of the instance: `0` is as the instance allows, and never more than that.", Kind::Choice { values: &["0", "2", "5", "10", "20", "50", "100", "500"] }),
    setting("shortcuts", "general", "header.shortcuts", "Buttons in the bar at the top, between the search and the notifications, for rows of the avatar's menu. The person adds or removes one with the eye of its row in that menu, not on the Profile screen.", Kind::Shortcuts),
    setting("timezone", "general", "settings.timezone", "Time zone for dates, reminders and quiet hours. The apps ask once when the device is elsewhere. Automations and reminders already made keep the zone they were made in, unless the person wants them moved: `move_schedules_from` of change_setting.", Kind::TimeZone),
    // Voice.
    setting("voice.read_aloud", "voice", "voice.speakReplies", "Read Bragnan's answers aloud.", TOGGLE),
    setting("voice.conversation", "voice", "voice.conversation", "After an answer is read aloud, listen again (needs read_aloud).", TOGGLE),
    setting("voice.rate", "voice", "voice.rate", "Speaking rate of the voice.", Kind::Number { min: 0.5, max: 2.0, whole: false }),
    setting("voice.wake_phrase", "voice", "wake.title", "The phrase that wakes Bragnan by voice, without touching anything: the person chooses it by saying it, then turns listening on for each of their devices.", SCREEN),
    setting("voice.talk", "voice", "talk.settings.title", "Talking in real time: the service, the model and the voice that hold the talk.", SCREEN),
    // Notifications.
    setting("notifications.push", "notifications", "notificationSettings.channels.push", "Push notifications on the person's browsers and phones.", TOGGLE),
    setting("notifications.email", "notifications", "notificationSettings.channels.email", "Notifications by email.", TOGGLE),
    setting("notifications.chat", "notifications", "notificationSettings.channels.chat", "Notifications in linked Telegram and WhatsApp chats.", TOGGLE),
    setting("notifications.quiet_hours", "notifications", "notificationSettings.quiet.title", "Hours when nothing interrupts the person.", Kind::Hours),
    setting("notifications.quiet_urgent", "notifications", "notificationSettings.quiet.urgent", "Urgent notifications still arrive during quiet hours.", TOGGLE),
    setting("notifications.digest", "notifications", "notificationSettings.digest.enable", "One email a day instead of one per notification.", TOGGLE),
    setting("notifications.digest_hour", "notifications", "notificationSettings.digest.hour", "Local hour of the daily digest email.", Kind::Number { min: 0.0, max: 23.0, whole: true }),
    setting("notifications.follow", "notifications", "notificationSettings.follow.enable", "Notifications are marked read by themselves once what they are about was decided or opened elsewhere.", TOGGLE),
    setting("notifications.reminders", "notifications", "notificationSettings.reminders.enable", "What waits for a decision of the person (an approval, a request at its limit, a change you propose) is said again until they decide it, a few times, each one later than the one before.", TOGGLE),
    setting("notifications.reminder_first", "notifications", "notificationSettings.reminders.first", "Minutes before the first of these reminders.", Kind::Choice { values: &["15", "30", "60", "120", "240"] }),
    setting("notifications.reminder_count", "notifications", "notificationSettings.reminders.count", "How many times one thing that waits is said again, at most.", Kind::Number { min: 1.0, max: 4.0, whole: true }),
    // Browser.
    setting("browser.recording", "agent", "browserSettings.recording", "Keep a picture of each step Bragnan takes in its browser.", Kind::Choice { values: &["off", "captures"] }),
    setting("browser.retention_days", "agent", "browserSettings.days", "Days browser pictures are kept.", Kind::Number { min: 1.0, max: 365.0, whole: true }),
    setting("browser.keep_sites", "agent", "browserSites.keep", "Sites remember the person in Bragnan's browser from one request to the next: signed in once, still signed in. Off forgets every site. The list, where one site is forgotten, is on the same screen.", TOGGLE),
    // In Settings only.
    setting("avatar", "general", "avatar.title", "The person's photo, drawn avatar or initials.", SCREEN),
    setting("permissions", "permissions", "settings.tabs.permissions", "What Bragnan may do on its own, ask first or never do.", SCREEN),
    setting("kill_switch", "permissions", "settings.permissions.killTitle", "Stop Bragnan at once.", SCREEN),
    setting("second_opinion", "permissions", "secondOpinion.label", "Before a weighty action that nobody is asked about, you check once more, apart from the conversation, that it fits what the person asked, and ask them if it does not. `free`: where you act without asking; `always`: also for what they allowed for good; `never`: no second look. What it finds is never overruled by you.", SCREEN),
    setting("hide_personal", "models", "hidePersonal.label", "Take the person's data out of what is sent to every model that is not on their own network: email addresses, phone numbers, bank accounts, payment cards, their name and the words they list there. Each gets a stand-in, and the real value is back before anybody reads the answer. Pictures, recordings and what is searched by meaning are sent as they are. A service can also be set to it for everyone, on its card.", SCREEN),
    setting("two_step_sign_in", "security", "security.title", "A code after the password at sign-in.", SCREEN),
    setting("passkeys", "security", "passkeys.title", "Sign in with a fingerprint, face or device PIN.", SCREEN),
    setting("api_tokens", "security", "apiTokens.title", "Tokens that let a program use Bragnan as the person.", SCREEN),
    setting("sessions", "sessions", "settings.tabs.sessions", "Signed-in devices and phones.", SCREEN),
    setting("models", "models", "settings.tabs.models", "Model providers, their keys, their order (the first answers, the others take over in that order when it fails or has no credit left), and which model answers. The lists say which day a service stops a model, and whoever chose it is told.", SCREEN),
    setting("model_choice", "models", "modelChoice.title", "The model the person chose in the composer (+ → Model) for the next message only or for every message; the chip under the message box resets it to their settings.", SCREEN),
    setting("budgets", "budgets", "settings.budgets.title", "Spending limits and usage.", SCREEN),
    setting("email_accounts", "email", "settings.tabs.email", "Email accounts Bragnan reads and writes.", SCREEN),
    setting("calendar_accounts", "calendars", "settings.tabs.calendars", "Calendars connected to Bragnan, and which ones are shown.", SCREEN),
    setting("contact_accounts", "contacts", "settings.tabs.contacts", "Address books connected to Bragnan (Google, Outlook, iCloud and other CardDAV servers, a vCard file), read only, and what is in them.", SCREEN),
    setting("bank_accounts", "bank", "settings.tabs.bank", "Bank accounts connected to Bragnan (SimpleFIN, Enable Banking, a statement file), read only, and their lines.", SCREEN),
    setting("health_data", "healthData", "settings.tabs.healthData", "What the person's phone says of their steps, sleep, heart, weight and workouts: seeing it, deleting it, and whether online models may read it.", SCREEN),
    setting("own_addresses", "addresses", "settings.tabs.addresses", "The person's own addresses on this server's domain: main address, aliases, temporary addresses.", SCREEN),
    setting("chat_apps", "chats", "settings.tabs.chats", "Chats linked to Bragnan (Telegram, WhatsApp, Discord…), and the groups and topics where it answers: every message or only when mentioned, for the person alone or for the members of a shared space, and which topic of the memory each one is about.", SCREEN),
    setting("workshop", "workshop", "settings.tabs.workshop", "The software Bragnan installed for the person, the space it takes, its snapshots, starting over.", SCREEN),
    setting("mcp_servers", "mcp", "settings.tabs.mcp", "Other apps connected through MCP. You propose one with connect_mcp_server, and can rename, turn off, check or remove one.", SCREEN),
    setting("api_connections", "apis", "settings.tabs.apis", "APIs Bragnan can call for the person (Notion, Linear, Stripe, any REST or GraphQL API), with their keys in the vault.", SCREEN),
    setting("ways_out", "waysOut", "settings.tabs.waysOut", "The IP address that websites see instead of the server's, for sites that refuse it (Bragnan or its browser is blocked or denied, often because the server is in a data center): the person's home connection, a VPN or a proxy; what goes through it (pages, browser, searches, APIs, programs, email, calendars, AI models), when for each one, and whether Bragnan goes on without it when it stops working.", SCREEN),
    setting("connected_accounts", "connections", "settings.tabs.connections", "Accounts connected with OAuth.", SCREEN),
    setting("people", "people", "settings.tabs.people", "People the person shares workspaces with, each workspace's name, icon and settings, inviting into one by name or by email, and the invitations that wait for the person.", SCREEN),
    setting("workspace_model_choice", "people", "modelChoice.workspace.title", "A shared space's owners and administrators: whether people may choose a model per message for work in that space, and which models (off by default).", SCREEN),
    // Administration.
    setting("shared_models", "providers", "settings.tabs.providers", "Administrators: model providers everyone can use.", SCREEN),
    setting("model_choice_policy", "providers", "modelChoice.admin.title", "Administrators: whether people may choose a model per message, and which models (all of them or a list).", SCREEN),
    setting("code_on_performance", "providers", "modelChoice.admin.code", "Administrators: when Bragnan writes code, it moves to the performance profile's models if there are some (on by default; never for a chosen model or private mode).", SCREEN),
    setting("limits_for_everyone", "limits", "settings.tabs.limits", "Administrators: spending limits on everyone, model prices, currency.", SCREEN),
    setting("local_models", "localModels", "settings.tabs.localModels", "Administrators: AI models that run on this server: install the part that runs them, find, download, set and remove models.", SCREEN),
    setting("voice_models", "voices", "settings.tabs.voices", "Administrators: what writes down what people say for everyone, the models of this server that write speech down, its voices that read aloud, and the one that tells voices apart.", SCREEN),
    setting("memory_search", "memory", "settings.tabs.memory", "Administrators: the model that searches memory by meaning.", SCREEN),
    setting("file_storage", "locations", "settings.tabs.locations", "Administrators: where files are stored.", SCREEN),
    setting("outgoing_email", "outgoing", "settings.tabs.outgoing", "Administrators: the email account (SMTP) this server sends notifications from.", SCREEN),
    setting("address_domain", "addressDomain", "settings.tabs.addressDomain", "Administrators: the domain people's own addresses are at, its mail provider and DNS records.", SCREEN),
    setting("domains", "domains", "settings.tabs.domains", "Administrators: the domains that open this Bragnan (proved through DNS), which one is the main one, and which one people's addresses use.", SCREEN),
    setting("subscription", "subscription", "settings.tabs.subscription", "The owner of an instance that a hosting service runs: the plan and its price, the state of the payment, what is used of the plan, and the way to a larger one, to the invoices and to the card. Every change is confirmed at the hosting service. An instance people host themselves has nothing of the kind, and nothing to pay for Bragnan.", SCREEN),
    setting("connected_services", "services", "settings.tabs.services", "Administrators: register this Bragnan with Google, Microsoft and Dropbox, so that people can connect their email, calendars and drives by signing in.", SCREEN),
    setting("sign_in_security", "signInProtection", "settings.tabs.signInProtection", "Administrators: the security of the sign-in page: how many wrong passwords are accepted before a wait, a captcha or check against robots (Bragnan's own, Cloudflare Turnstile, hCaptcha, reCAPTCHA, Friendly Captcha), who is held back now and letting them in, and how many accounts have a second step.", SCREEN),
    setting("single_sign_on", "signOn", "settings.tabs.signOn", "Administrators: let people sign in with an OpenID Connect identity provider.", SCREEN),
    setting("chat_app_bots", "chatApps", "settings.tabs.chatApps", "Administrators: the Telegram bot, the WhatsApp number and notifications on phones, for this server.", SCREEN),
    setting("retention", "retention", "settings.tabs.retention", "Administrators: the largest file, space per person, days in the trash, how long a sign-in or a paired device lasts, requests per minute.", SCREEN),
    setting("shared_ways_out", "sharedWaysOut", "settings.tabs.sharedWaysOut", "Administrators: the VPN or the proxy that serves everyone, for websites that refuse or blocked the IP address of the server (often because it is in a data center).", SCREEN),
    setting("server_terminal", "terminal", "settings.tabs.terminal", "Administrators: a terminal of the server in the app, opened by a person with a code of their authenticator app, how long a code is good, and sending files to the server from it. You have no part in it: you cannot open it, type in it or read it.", SCREEN),
    setting("network", "network", "settings.tabs.network", "Administrators: servers of the private network Bragnan may reach (mail, calendars, MCP, password managers, SSH), app catalogs and trusted publishers.", SCREEN),
    setting("updates", "updates", "settings.tabs.updates", "Administrators: new versions of Bragnan, and whether beta versions are offered.", SCREEN),
    setting("server", "server", "settings.tabs.server", "Administrators: optional parts (antivirus, voice, sandbox, email addresses), backups and the antivirus address.", SCREEN),
    setting("instance", "instance", "settings.tabs.instance", "Administrators: pause everyone, the code sandbox.", SCREEN),
    setting("accounts", "members", "settings.tabs.members", "Administrators: the accounts of this instance: invite someone, deactivate or reactivate one. There is no open registration, and no setting for it: nobody signs up or creates an account without an invitation, except the people of an identity provider when single sign-on creates theirs.", SCREEN),
    setting("autonomy", "autonomy", "settings.tabs.autonomy", "Administrators: how much Bragnan does without asking, for whom, and what always asks.", SCREEN),
    setting("features", "features", "settings.tabs.features", "Administrators: everything that is on or off for everyone, in one list (the browser, the workshop, internet access for programs, voice, other programs that talk to Bragnan like to a model…): what each one does, whether it is on, and why it cannot be changed.", SCREEN),
    setting("science_kits", "kits", "settings.tabs.kits", "Administrators: science kits for everyone's workshop (data, R, CAD, OpenFOAM, chemistry, biology, maps, LaTeX…): install, update, uninstall, and how well each fits on this server.", SCREEN),
    setting("audit_log", "audit", "settings.tabs.audit", "Administrators: the audit log, who did what and when.", SCREEN),
];

pub fn get(id: &str) -> Option<&'static Setting> {
    CATALOG.iter().find(|s| s.id == id)
}

/// What a section of Administration asks of the role of the person (ADR-0096); none for the
/// sections of My Bragnan. The same as `needs` in `settingsTabs.ts`, compared by a test.
pub fn needs(section: &str) -> Option<Capability> {
    Some(match section {
        "members" | "directory" => Capability::People,
        "subscription" => Capability::Owners,
        "roles" => Capability::Roles,
        "audit" => Capability::Audit,
        "providers" | "localModels" | "voices" | "memory" => Capability::Models,
        "limits" => Capability::Limits,
        "instance" | "autonomy" | "kits" | "features" => Capability::Features,
        "apps" => Capability::Apps,
        "services" | "chatApps" | "githubApp" | "domains" | "addressDomain" | "outgoing" => {
            Capability::Connections
        }
        "signOn" | "signInProtection" | "server" | "work" | "locations" | "retention" | "network"
        | "sharedWaysOut" | "terminal" | "updates" => Capability::Server,
        _ => return None,
    })
}

/// The space of the app a section is in (`panel` in `settingsTabs.ts`).
pub fn space(section: &str) -> &'static str {
    if needs(section).is_some() {
        "Administration"
    } else {
        "My Bragnan"
    }
}

/// Settings described in one answer.
const MOST: usize = 8;

/// The settings that `query` names by a word of their id or of what they do, best first, each with how well
/// it fits.
pub fn find(query: &str) -> Vec<(usize, &'static Setting)> {
    lookup::best(CATALOG, query, MOST, text)
}

/// The name of a setting, and what is said about it.
pub fn text(s: &Setting) -> (String, String) {
    (s.id.replace(['.', '_'], " "), s.about.into())
}

/// The person's current values of the comfort settings.
pub struct Snapshot {
    me: profile::Me,
    voice: voice::Settings,
    notify: bragnan_notify::settings::Settings,
    browser: browser_recording::Settings,
    keep_sites: bool,
}

pub async fn snapshot(db: &Db, scope: Scope) -> Result<Snapshot, Error> {
    let me = profile::me(db, scope).await?;
    let mut tx = db.scoped(scope).await?;
    let voice = voice::settings(&mut tx).await?;
    let notify = bragnan_notify::settings::get(&mut tx).await?;
    let browser = browser_recording::settings(&mut tx).await?;
    let keep_sites = browser_sites::on(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Snapshot {
        me,
        voice,
        notify,
        browser,
        keep_sites,
    })
}

fn hhmm(minutes: i16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

impl Snapshot {
    /// The current value of setting `id`; `None` for settings changed on their screen only.
    pub fn value(&self, id: &str) -> Option<Value> {
        let u = &self.me.user;
        let n = &self.notify;
        Some(match id {
            "first_name" => json!(u.first_name),
            "last_name" => json!(u.last_name),
            "language" => json!(u.locale),
            "theme" => json!(u.theme),
            "hologram" => json!(u.preferences.hologram),
            "right_click" => json!(u.preferences.right_click),
            "layout" => json!(u.preferences.layout),
            "layout_phone" => json!(u.preferences.layout_phone),
            "first_page" => json!(match u.preferences.first_page.as_str() {
                "" => "none",
                page => page,
            }),
            "accent" => json!(u.preferences.accent),
            "sphere" => json!(u.preferences.sphere),
            "corrections" => json!(u.preferences.corrections),
            "corrections_topics" => json!(u.preferences.corrections_topics),
            "corrections_files" => json!(u.preferences.corrections_files),
            "corrections_tasks" => json!(u.preferences.corrections_tasks),
            "corrections_approvals" => json!(u.preferences.corrections_approvals),
            "corrections_notifications" => json!(u.preferences.corrections_notifications),
            "corrections_drafts" => json!(u.preferences.corrections_drafts),
            "corrections_limits" => json!(u.preferences.corrections_limits),
            "requests_go_on" => match u.preferences.go_on_alone {
                0 => json!("off"),
                n => json!(n.to_string()),
            },
            "tasks_alone" => json!(u.preferences.tasks_alone),
            "advice" => json!(u.preferences.advice),
            "usual_thinking" => json!(u.preferences.usual_thinking),
            "usual_research" => json!(u.preferences.usual_research),
            "usual_check" => json!(u.preferences.usual_check),
            "usual_fast" => json!(u.preferences.usual_fast),
            "urgent" => json!(u.preferences.urgent),
            "requests_together" => json!(u.preferences.together),
            "helpers_talk" => json!(u.preferences.helpers_talk),
            "automation_care" => json!(u.preferences.automation_care),
            "tested_code" => json!(u.preferences.tested_code),
            "sort_files" => json!(u.preferences.sort_files),
            "memory_tidy" => json!(u.preferences.memory_tidy),
            "memory_tidy_every" => json!(u.preferences.memory_tidy_every),
            "memory_reread" => json!(u.preferences.memory_reread),
            "memory_daily" => json!(u.preferences.memory_daily.to_string()),
            "shortcuts" if u.preferences.header.is_empty() => json!("none"),
            "shortcuts" => json!(u.preferences.header.join(", ")),
            "timezone" => json!(u.timezone),
            "voice.read_aloud" => json!(self.voice.speak_replies),
            "voice.conversation" => json!(self.voice.conversation),
            "voice.rate" => json!(self.voice.rate),
            "notifications.push" => json!(n.push_enabled),
            "notifications.email" => json!(n.email_enabled),
            "notifications.chat" => json!(n.chat_enabled),
            "notifications.quiet_hours" => match (n.quiet_start, n.quiet_end) {
                (Some(start), Some(end)) => json!(format!("{}-{}", hhmm(start), hhmm(end))),
                _ => json!("off"),
            },
            "notifications.quiet_urgent" => json!(n.quiet_allow_urgent),
            "notifications.digest" => json!(n.digest_enabled),
            "notifications.digest_hour" => json!(n.digest_hour),
            "notifications.follow" => json!(n.follow),
            "notifications.reminders" => json!(n.reminders),
            "notifications.reminder_first" => json!(n.reminder_first_min.to_string()),
            "notifications.reminder_count" => json!(n.reminder_count),
            "browser.recording" => json!(match self.browser.recording {
                Recording::Off => "off",
                Recording::Captures => "captures",
            }),
            "browser.retention_days" => json!(self.browser.retention_days),
            "browser.keep_sites" => json!(self.keep_sites),
            _ => return None,
        })
    }
}

fn invalid(message: String) -> Error {
    Error::new(ErrorKind::Validation, message)
}

fn toggle(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_lowercase().as_str() {
            "on" | "true" | "yes" => Some(true),
            "off" | "false" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn minutes(text: &str) -> Option<i16> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (i16, i16) = (h.parse().ok()?, m.parse().ok()?);
    if (0..24).contains(&h) && (0..60).contains(&m) {
        Some(h * 60 + m)
    } else {
        None
    }
}

/// Checks `value` against the setting's kind and gives it in its stored form.
pub fn parse(s: &Setting, value: &Value) -> Result<Value, Error> {
    let id = s.id;
    let text = value.as_str().map(str::trim);
    let bad = || invalid(format!("“{value}” is not a valid value for {id}."));
    match s.kind {
        Kind::ScreenOnly => Err(Error::new(
            ErrorKind::Forbidden,
            format!("{id} is changed by the person on its screen, never from the chat."),
        )),
        Kind::Text { min, max } => {
            let t = text.ok_or_else(bad)?;
            if !(min..=max).contains(&t.chars().count()) || t.chars().any(char::is_control) {
                return Err(bad());
            }
            Ok(json!(t))
        }
        Kind::Choice { values } => {
            let t = text.map(str::to_lowercase).ok_or_else(bad)?;
            if values.contains(&t.as_str()) {
                Ok(json!(t))
            } else {
                Err(invalid(format!("{id} is one of: {}.", values.join(", "))))
            }
        }
        Kind::Toggle => toggle(value).map(Value::Bool).ok_or_else(bad),
        Kind::Number { min, max, whole } => {
            let n = value
                .as_f64()
                .or_else(|| text.and_then(|t| t.parse::<f64>().ok()))
                .ok_or_else(bad)?;
            if !(min..=max).contains(&n) || (whole && n.fract() != 0.0) {
                return Err(invalid(format!("{id} goes from {min} to {max}.")));
            }
            Ok(if whole { json!(n as i64) } else { json!(n) })
        }
        Kind::TimeZone => {
            let t = text.ok_or_else(bad)?;
            validate::timezone(t).map(Value::String).map_err(|_| bad())
        }
        Kind::Shortcuts => {
            let t = text.ok_or_else(bad)?;
            if t.is_empty() || t.eq_ignore_ascii_case("none") {
                return Ok(json!("none"));
            }
            let items: Vec<&str> = t.split(',').map(str::trim).collect();
            // A workspace is named here; `change` finds which one it is.
            match items
                .iter()
                .find(|i| !header_item(i) && !i.starts_with(HEADER_WORKSPACE))
            {
                Some(unknown) => Err(invalid(format!(
                    "There is no row “{unknown}”. The rows are: {}, {HEADER_WORKSPACE}<name>.",
                    HEADER_ITEMS.join(", ")
                ))),
                None => Ok(json!(items.join(", "))),
            }
        }
        // `change` finds which one it is.
        Kind::Page => match text.ok_or_else(bad)? {
            "" => Ok(json!("none")),
            t if t.eq_ignore_ascii_case("none") => Ok(json!("none")),
            t => Ok(json!(t)),
        },
        Kind::Hours => {
            let t = text.ok_or_else(bad)?;
            if t.eq_ignore_ascii_case("off") {
                return Ok(json!("off"));
            }
            let (from, to) = t.split_once('-').ok_or_else(bad)?;
            match (minutes(from), minutes(to)) {
                (Some(a), Some(b)) if a != b => Ok(json!(format!("{}-{}", hhmm(a), hhmm(b)))),
                _ => Err(bad()),
            }
        }
    }
}

/// A change made: the value before and after.
pub struct Changed {
    pub setting: &'static Setting,
    pub before: Value,
    pub after: Value,
}

/// The id of the page a value [`parse`] accepted names; empty for none.
async fn a_page(db: &Db, scope: Scope, named: &str) -> Result<String, Error> {
    if named == "none" {
        return Ok(String::new());
    }
    let mut tx = db.scoped(scope).await?;
    let all = bragnan_pages::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let id = Uuid::parse_str(named).ok();
    let low = named.to_lowercase();
    let mut found = all
        .iter()
        .filter(|p| id == Some(p.id) || p.name.to_lowercase() == low);
    match (found.next(), found.next()) {
        (Some(p), None) => Ok(p.id.to_string()),
        (Some(_), Some(_)) => Err(invalid(format!(
            "Several pages are called “{named}”: give the id of one, from list_pages."
        ))),
        _ => Err(invalid(format!(
            "There is no page “{named}”: list_pages gives them."
        ))),
    }
}

/// The shortcuts of a value [`parse`] accepted, with the ids of the workspaces it names.
fn shortcuts(me: &profile::Me, value: &str) -> Result<Vec<String>, Error> {
    if value == "none" {
        return Ok(Vec::new());
    }
    value
        .split(", ")
        .map(|item| match item.strip_prefix(HEADER_WORKSPACE) {
            Some(name) if !header_item(item) => me
                .workspaces
                .iter()
                .find(|w| w.name.eq_ignore_ascii_case(name.trim()))
                .map(|w| format!("{HEADER_WORKSPACE}{}", w.id))
                .ok_or_else(|| invalid(format!("There is no workspace “{name}”."))),
            _ => Ok(item.to_owned()),
        })
        .collect()
}

/// Changes setting `id` for the person, through the same functions as the app.
pub async fn change(db: &Db, scope: Scope, id: &str, value: &Value) -> Result<Changed, Error> {
    let Some(setting) = get(id) else {
        return Err(invalid(format!("There is no setting “{id}”.")));
    };
    let new = parse(setting, value)?;
    let before = snapshot(db, scope).await?;
    let old = before.value(id).unwrap_or(Value::Null);
    let text = new.as_str().unwrap_or_default().to_owned();
    let on = new.as_bool().unwrap_or_default();
    let number = new.as_f64().unwrap_or_default();
    match id {
        "first_name"
        | "last_name"
        | "language"
        | "theme"
        | "hologram"
        | "right_click"
        | "layout"
        | "layout_phone"
        | "first_page"
        | "accent"
        | "sphere"
        | "corrections"
        | "corrections_topics"
        | "corrections_files"
        | "corrections_tasks"
        | "corrections_notifications"
        | "corrections_drafts"
        | "corrections_limits"
        | "requests_go_on"
        | "tasks_alone"
        | "advice"
        | "usual_thinking"
        | "usual_research"
        | "usual_check"
        | "usual_fast"
        | "urgent"
        | "requests_together"
        | "helpers_talk"
        | "automation_care"
        | "tested_code"
        | "sort_files"
        | "memory_tidy"
        | "memory_tidy_every"
        | "memory_reread"
        | "memory_daily"
        | "shortcuts"
        | "timezone" => {
            let mut u = ProfileUpdate::default();
            match id {
                "first_name" => u.first_name = Some(text),
                "last_name" => u.last_name = Some(text),
                "language" => u.locale = Some(text),
                "theme" => u.theme = Some(text),
                "hologram" => {
                    u.preferences = Some(PreferencesUpdate {
                        hologram: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "right_click" => {
                    u.preferences = Some(PreferencesUpdate {
                        right_click: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "layout" => {
                    u.preferences = Some(PreferencesUpdate {
                        layout: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "layout_phone" => {
                    u.preferences = Some(PreferencesUpdate {
                        layout_phone: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "first_page" => {
                    u.preferences = Some(PreferencesUpdate {
                        first_page: Some(a_page(db, scope, &text).await?),
                        ..PreferencesUpdate::default()
                    });
                }
                "accent" => {
                    u.preferences = Some(PreferencesUpdate {
                        accent: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "sphere" => {
                    u.preferences = Some(PreferencesUpdate {
                        sphere: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "urgent" => {
                    u.preferences = Some(PreferencesUpdate {
                        urgent: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "requests_together" => {
                    u.preferences = Some(PreferencesUpdate {
                        together: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "helpers_talk" => {
                    u.preferences = Some(PreferencesUpdate {
                        helpers_talk: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_topics" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_topics: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_files" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_files: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_tasks" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_tasks: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_notifications" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_notifications: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_drafts" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_drafts: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "corrections_limits" => {
                    u.preferences = Some(PreferencesUpdate {
                        corrections_limits: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "requests_go_on" => {
                    u.preferences = Some(PreferencesUpdate {
                        go_on_alone: Some(text.parse().unwrap_or(0)),
                        ..PreferencesUpdate::default()
                    });
                }
                "advice" => {
                    u.preferences = Some(PreferencesUpdate {
                        advice: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "usual_thinking" => {
                    u.preferences = Some(PreferencesUpdate {
                        usual_thinking: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "usual_research" => {
                    u.preferences = Some(PreferencesUpdate {
                        usual_research: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "usual_check" => {
                    u.preferences = Some(PreferencesUpdate {
                        usual_check: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "usual_fast" => {
                    u.preferences = Some(PreferencesUpdate {
                        usual_fast: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "tasks_alone" => {
                    u.preferences = Some(PreferencesUpdate {
                        tasks_alone: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "automation_care" => {
                    u.preferences = Some(PreferencesUpdate {
                        automation_care: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "tested_code" => {
                    u.preferences = Some(PreferencesUpdate {
                        tested_code: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "sort_files" => {
                    u.preferences = Some(PreferencesUpdate {
                        sort_files: Some(on),
                        ..PreferencesUpdate::default()
                    });
                }
                "memory_tidy_every" => {
                    u.preferences = Some(PreferencesUpdate {
                        memory_tidy_every: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "memory_reread" => {
                    u.preferences = Some(PreferencesUpdate {
                        memory_reread: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "memory_daily" => {
                    u.preferences = Some(PreferencesUpdate {
                        memory_daily: Some(text.parse().unwrap_or(0)),
                        ..PreferencesUpdate::default()
                    });
                }
                "memory_tidy" => {
                    u.preferences = Some(PreferencesUpdate {
                        memory_tidy: Some(text),
                        ..PreferencesUpdate::default()
                    });
                }
                "shortcuts" => {
                    u.preferences = Some(PreferencesUpdate {
                        header: Some(shortcuts(&before.me, &text)?),
                        ..PreferencesUpdate::default()
                    });
                }
                _ => u.timezone = Some(text),
            }
            profile::update(db, scope, u).await?;
        }
        "voice.read_aloud" | "voice.conversation" | "voice.rate" => {
            let mut s = before.voice;
            match id {
                "voice.read_aloud" => {
                    s.speak_replies = on;
                    // Listening again needs answers read aloud.
                    s.conversation = s.conversation && on;
                }
                "voice.conversation" => {
                    s.conversation = on;
                    s.speak_replies = s.speak_replies || on;
                }
                _ => s.rate = number as f32,
            }
            let mut tx = db.scoped(scope).await?;
            voice::set(&mut tx, scope, s).await?;
            tx.commit().await.map_err(db_err)?;
        }
        "browser.recording" | "browser.retention_days" => {
            let mut s = before.browser;
            if id == "browser.recording" {
                s.recording = if text == "captures" {
                    Recording::Captures
                } else {
                    Recording::Off
                };
            } else {
                s.retention_days = number as i32;
            }
            let mut tx = db.scoped(scope).await?;
            browser_recording::set(&mut tx, scope, s).await?;
            tx.commit().await.map_err(db_err)?;
        }
        "browser.keep_sites" => {
            let mut tx = db.scoped(scope).await?;
            browser_sites::set(&mut tx, scope, on).await?;
            tx.commit().await.map_err(db_err)?;
        }
        _ => {
            let mut s = before.notify;
            match id {
                "notifications.push" => s.push_enabled = on,
                "notifications.email" => s.email_enabled = on,
                "notifications.chat" => s.chat_enabled = on,
                "notifications.quiet_urgent" => s.quiet_allow_urgent = on,
                "notifications.digest" => s.digest_enabled = on,
                "notifications.digest_hour" => s.digest_hour = number as i16,
                "notifications.follow" => s.follow = on,
                "notifications.reminders" => s.reminders = on,
                "notifications.reminder_first" => {
                    s.reminder_first_min = text.parse().map_err(|_| Error::field("value", "invalid"))?;
                }
                "notifications.reminder_count" => s.reminder_count = number as i16,
                _ => {
                    let span = text.split_once('-').map(|(a, b)| (minutes(a), minutes(b)));
                    (s.quiet_start, s.quiet_end) = match span {
                        Some((Some(a), Some(b))) => (Some(a), Some(b)),
                        _ => (None, None),
                    };
                }
            }
            let mut tx = db.scoped(scope).await?;
            bragnan_notify::settings::put(&mut tx, &s).await?;
            tx.commit().await.map_err(db_err)?;
        }
    }
    let after = snapshot(db, scope).await?.value(id).unwrap_or(Value::Null);
    Ok(Changed {
        setting,
        before: old,
        after,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn ids_are_unique_and_values_are_checked() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        let p = |id: &str, v: Value| parse(get(id).unwrap(), &v);
        assert_eq!(p("theme", json!("Dark")).unwrap(), json!("dark"));
        assert!(p("theme", json!("purple")).is_err());
        assert_eq!(p("voice.read_aloud", json!("on")).unwrap(), json!(true));
        assert_eq!(p("voice.rate", json!("1.5")).unwrap(), json!(1.5));
        assert!(p("voice.rate", json!(3)).is_err());
        assert_eq!(p("notifications.digest_hour", json!(8)).unwrap(), json!(8));
        assert!(p("notifications.digest_hour", json!(8.5)).is_err());
        assert_eq!(
            p("notifications.quiet_hours", json!("22:00-7:30")).unwrap(),
            json!("22:00-07:30")
        );
        assert!(p("notifications.quiet_hours", json!("25:00-07:00")).is_err());
        assert!(p("timezone", json!("Europe/Paris")).is_ok());
        assert_eq!(
            p("shortcuts", json!("files,theme")).unwrap(),
            json!("files, theme")
        );
        assert_eq!(p("shortcuts", json!("")).unwrap(), json!("none"));
        assert!(p("shortcuts", json!("workspace:Family")).is_ok());
        assert!(p("shortcuts", json!("files, somewhere")).is_err());
    }

    /// Words of what guards the account and the permissions.
    const GUARDED: [&str; 10] = [
        "permission",
        "policy",
        "approval",
        "grant",
        "halt",
        "kill",
        "token",
        "password",
        "passkey",
        "security",
    ];

    #[test]
    fn security_settings_never_change_from_the_chat() {
        let screen_only = CATALOG.iter().filter(|s| s.kind == Kind::ScreenOnly);
        for s in screen_only {
            let e = parse(s, &json!("off")).unwrap_err();
            assert_eq!(e.kind, ErrorKind::Forbidden, "{}", s.id);
        }
        for s in CATALOG {
            let guarded = GUARDED.iter().any(|w| s.id.contains(w) || s.section.contains(w));
            assert!(!guarded || s.kind == Kind::ScreenOnly, "{}", s.id);
        }
    }

    #[test]
    fn finding_matches_words() {
        let first = |query: &str| find(query)[0].1.id;
        assert_eq!(first("quiet hours"), "notifications.quiet_hours");
        assert_eq!(first("dark theme"), "theme");
        // What does not exist is found where that is said.
        for query in [
            "open registration sign up",
            "let everybody create an account without invitation",
        ] {
            assert!(find(query).iter().any(|(_, s)| s.id == "accounts"), "{query}");
        }
        assert!(find("giraffe").is_empty());
    }

    /// What the assistant searches for when somebody meets a problem, not the name of the setting: by its words alone, for the
    /// instances that have no embedder. A miss was once told as "Bragnan has no such setting".
    #[test]
    fn a_problem_finds_the_setting_that_solves_it() {
        for (query, id) in [
            ("IP address", "ways_out"),
            ("outgoing IP address", "ways_out"),
            ("browser IP address", "ways_out"),
            ("website blocked datacenter IP", "ways_out"),
            ("reddit blocked", "ways_out"),
            ("bypass blocking", "ways_out"),
            ("residential proxy", "ways_out"),
            ("vpn", "ways_out"),
            ("access denied by a website", "ways_out"),
            ("stop asking me for permission", "permissions"),
            ("spending too much money", "budgets"),
            ("read answers aloud", "voice.read_aloud"),
            ("connect my bank API key", "api_connections"),
            ("move to another time zone", "timezone"),
        ] {
            let found: Vec<&str> = find(query).iter().map(|(_, s)| s.id).collect();
            assert!(found.contains(&id), "{query}: {found:?}");
        }
        let ways = |query: &str| crate::about::find(query).iter().any(|t| t.name == "Ways out");
        for query in [
            "IP address",
            "site blocks browser",
            "website blocked",
            "blocked by reddit",
            "data center IP",
            "vpn",
        ] {
            assert!(ways(query), "{query}");
        }
    }

    /// The catalog and the web app agree: every section exists there and every label is a message.
    #[test]
    fn sections_and_labels_exist_in_the_web_app() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let tabs = read("apps/web/src/lib/settingsTabs.ts");
        let en = read("packages/i18n/messages/en.json");
        let en: Value = serde_json::from_str(&en).unwrap();
        for s in CATALOG {
            let section = format!("id: \"{}\"", s.section);
            let at = tabs.find(&section).unwrap_or_else(|| panic!("{section}"));
            let panel = if space(s.section) == "Administration" {
                "admin"
            } else {
                "account"
            };
            let declared = tabs[at..].split("panel: \"").nth(1).unwrap_or_default();
            assert!(declared.starts_with(panel), "{section} is in {panel}");
            let found = s.label.split('.').try_fold(&en, |v, k| v.get(k));
            assert!(found.is_some_and(Value::is_string), "label {}", s.label);
        }
    }
}
