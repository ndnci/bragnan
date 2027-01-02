// A sample in French, on purpose. cspell:ignore attente vous
//! The few texts the server writes itself (emails, birthday reminders, the test notification), in
//! the languages of the interface. Everything else is localized by the clients.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    /// `{url}`
    pub open_link: &'static str,
    /// Somebody shares a page with the person: `{name}`
    pub page_shared: &'static str,
    /// Somebody lets the person into a home: `{name}`
    pub home_shared: &'static str,
    /// {name} invites the person into {space}, and what that means.
    pub space_invited: &'static str,
    pub space_invited_body: &'static str,
    /// Somebody was answered in a conversation of a shared space: `{name}`, `{asked}`
    pub space_answered: &'static str,
    /// Who runs a shared space paused the automation of somebody else there: `{name}`
    pub space_paused: &'static str,
    pub email_footer: &'static str,
    /// `{n}`
    pub digest_subject: &'static str,
    pub digest_intro: &'static str,
    /// `{name}`
    pub birthday_today: &'static str,
    /// `{name}`
    pub birthday_soon: &'static str,
    /// `{name}`, `{age}`
    pub birthday_age: &'static str,
    /// Whose turn it is on a page (ADR-0308): `{duty}`
    pub turn_yours: &'static str,
    /// `{page}`, `{name}`
    pub turn_yours_after: &'static str,
    pub test_title: &'static str,
    pub test_body: &'static str,
    /// The test email of Administration, Outgoing email.
    pub outgoing_title: &'static str,
    pub outgoing_body: &'static str,
    /// The email of an invitation. `{name}`: who invites; `{space}`: the shared space it is for.
    pub invitation_title: &'static str,
    pub invitation_body: &'static str,
    pub invitation_space_title: &'static str,
    pub invitation_space_body: &'static str,
    /// Before the link, on a line of its own.
    pub invitation_link: &'static str,
    /// `{days}`
    pub invitation_days: &'static str,
    /// `{name}`
    pub invitation_footer: &'static str,
    /// `{version}`
    pub update_title: &'static str,
    pub update_body: &'static str,
    /// Updates install themselves (ADR-0121): said once, a day before the first one can. `{time}`
    pub auto_updates_title: &'static str,
    pub auto_updates_body: &'static str,
    /// `{version}`
    pub auto_updated_title: &'static str,
    pub auto_updated_body: &'static str,
    /// `{version}`, `{current}`
    pub auto_failed_title: &'static str,
    pub auto_failed_body: &'static str,
    /// To administrators: the server suffers, and Bragnan's own work waits (ADR-0127).
    pub strain_title: &'static str,
    /// `{load}`, `{cores}`
    pub strain_load: &'static str,
    pub strain_memory: &'static str,
    pub strain_worker: &'static str,
    /// To administrators, once: the code sandbox turned itself off. `{reason}`: the engine's words.
    pub security_check_title: &'static str,
    pub security_check_body: &'static str,
    pub sandbox_off_title: &'static str,
    pub sandbox_off_body: &'static str,
    pub sandbox_limits_title: &'static str,
    pub sandbox_limits_body: &'static str,
    /// Something is often full (ADR-0142), then what it is.
    pub limit_reached_title: &'static str,
    pub limit_programs_body: &'static str,
    pub limit_workshops_body: &'static str,
    pub limit_worker_body: &'static str,
    /// `{domain}`: a verified domain no longer reaches the server (ADR-0075).
    pub domain_failing_title: &'static str,
    pub domain_failing_body: &'static str,
    /// `{domain}`: something still calls a former main domain (ADR-0265).
    pub domain_former_title: &'static str,
    pub domain_former_body: &'static str,
    /// `{person}` opened a terminal of the server (ADR-0263).
    pub terminal_title: &'static str,
    pub terminal_body: &'static str,
    /// `{model}`, `{date}`: a model someone chose is about to end (ADR-0168), then `{provider}`.
    pub model_ending_title: &'static str,
    pub model_ending_body: &'static str,
    /// `{model}`: its service took it out of its list, then `{provider}`.
    pub model_gone_title: &'static str,
    pub model_gone_body: &'static str,
    /// `{provider}`, `{model}`: what the service recommends.
    pub model_instead: &'static str,
    /// `{app}`, `{version}`: to reviewers, a submission waits.
    pub submission_title: &'static str,
    pub submission_body: &'static str,
    /// `{app}`, `{version}`: to the submitter.
    pub published_title: &'static str,
    pub published_body: &'static str,
    /// `{app}`, `{version}`: to the submitter; the body is the reviewer's reason.
    pub rejected_title: &'static str,
    /// To the author, after [`Self::published_title`]: the reviewers of the catalog accepted it (ADR-0065).
    pub catalog_accepted_body: &'static str,
    /// `{reason}`: to the author, after [`Self::rejected_title`]: they refused it.
    pub catalog_refused_body: &'static str,
    /// `{app}`, `{version}`: to somebody who has an earlier version of an app or of a skill.
    pub new_version_title: &'static str,
    pub new_version_body: &'static str,
    /// `{app}`, `{version}`: to the submitter; the body is the reason.
    pub unpublished_title: &'static str,
    /// `{name}`, `{app}`: to administrators, a member asks for an app; the body is their note.
    pub app_request_title: &'static str,
    pub app_request_body: &'static str,
    /// `{app}`: to the members who asked, an administrator installed it.
    pub app_ready_title: &'static str,
    pub app_ready_body: &'static str,
    /// `{app}`: to the member who asked, an administrator declined.
    pub app_declined_title: &'static str,
    /// The features people can ask for, in the order of
    /// `bragnan_agent::feature_requests::Feature::ALL` (ADR-0091).
    pub features: [&'static str; 14],
    /// `{services}`: under the name of one that a service of models creates (ADR-0253).
    pub feature_services: &'static str,
    /// `{name}`, `{feature}`: to administrators, someone asks for a feature that is off; the body
    /// starts with what it is for.
    pub feature_request_title: &'static str,
    /// `{name}`, `{setting}`: the same for a setting or a part of the server (ADR-0140).
    pub setting_request_title: &'static str,
    /// After either, and after what it is for.
    pub setting_request_body: &'static str,
    /// What someone who may not change the limits writes to those who may (ADR-0223). `{count}`: their requests.
    pub limit_ask_note: &'static str,
    /// `{setting}`: to who asked, an administrator accepted it.
    pub setting_on_title: &'static str,
    pub setting_on_body: &'static str,
    /// The same, for a part that takes a while to install.
    pub part_on_title: &'static str,
    pub part_on_body: &'static str,
    /// `{setting}`: to who asked, an administrator declined; the body is the one of a feature.
    pub setting_declined_title: &'static str,
    /// `{name}`: to who runs the server, someone finds their request too slow (ADR-0124).
    pub slow_request_title: &'static str,
    pub slow_request_body: &'static str,
    /// To its owner, an administrator stopped it from the server's activity.
    pub request_stopped_title: &'static str,
    pub request_stopped_body: &'static str,
    /// `{feature}`: to who asked, an administrator turned it on.
    pub feature_on_title: &'static str,
    pub feature_on_body: &'static str,
    /// `{feature}`: to who asked, an administrator declined.
    pub feature_declined_title: &'static str,
    pub feature_declined_body: &'static str,
    /// `{feature}`: what approving does, to an administrator whose assistant needs it.
    pub feature_note_admin: &'static str,
    /// The same, to someone who is not an administrator.
    pub feature_note_member: &'static str,
    /// `{reason}`: why the assistant asks, in its own words, before one of these notes.
    pub assistant_reason: &'static str,
    /// Before the settings of the instance the assistant would change, one per line.
    pub instance_setting: &'static str,
    /// What the assistant would do on a web page, the site on the next line. `{target}`: a button, a
    /// link or a field, as the page calls it.
    pub page_click: &'static str,
    /// `{value}`, `{target}`: and the same with the form sent at once.
    pub page_write: &'static str,
    pub page_write_send: &'static str,
    /// `{target}`: filled with something of the vault, never shown.
    pub page_secret: &'static str,
    pub page_secret_send: &'static str,
    /// `{value}`, `{target}`: an option of a list.
    pub page_choose: &'static str,
    /// `{key}`: a key of the keyboard.
    pub page_press: &'static str,
    pub page_back: &'static str,
    /// `{amount}`, `{product}`.
    pub page_pay: &'static str,
    /// `{file}`, `{size}`.
    pub page_upload: &'static str,
    /// `{skill}`: what the assistant learned from a request (ADR-0095), in use already or not.
    pub skill_learned_title: &'static str,
    pub skill_improved_title: &'static str,
    pub skill_review_title: &'static str,
    pub skill_change_title: &'static str,
    pub skill_merge_title: &'static str,
    pub skill_retire_title: &'static str,
    /// What was found in the conversations of the day (ADR-0256). `{count}`: finds that wait, finds kept.
    pub memory_found_title: &'static str,
    pub memory_found_asked: &'static str,
    pub memory_found_kept: &'static str,
    /// The look over the memory (ADR-0191). `{count}`: proposals that wait, memories put together.
    pub memory_tidy_title: &'static str,
    pub memory_tidy_asked: &'static str,
    pub memory_tidy_done: &'static str,
    /// Titles of topics that were misleading (ADR-0297). `{from}`, `{to}`.
    pub topic_titles_title: &'static str,
    pub topic_titles_line: &'static str,
    /// `{name}`: a model the person trains is ready (ADR-0114), and what it is worth.
    pub training_ready_title: &'static str,
    pub training_better: &'static str,
    pub training_unsure: &'static str,
    pub training_no_better: &'static str,
    pub training_failed_title: &'static str,
    pub training_failed_body: &'static str,
    pub robot_better: &'static str,
    pub robot_unsure: &'static str,
    pub robot_no_better: &'static str,
    pub robot_failed: &'static str,
    /// `{name}`: the examples written for a small model wait for the person.
    pub teaching_review_title: &'static str,
    pub teaching_review_body: &'static str,
    pub teaching_ready_body: &'static str,
    pub teaching_failed_body: &'static str,
    /// A tool call of the assistant waits for the person's approval.
    pub approval_title: &'static str,
    /// `{action}`: the tool's title.
    pub approval_body: &'static str,
    /// The same, asked by a run of `{automation}`: nobody is there to see what waits.
    pub approval_automation_title: &'static str,
    /// `{action}`: the tool's title.
    pub approval_automation_body: &'static str,
    /// `{name}`: a connected service that asks the person something in the middle of an action.
    pub question_title: &'static str,
    /// The assistant asks the person's phone for something (ADR-0171).
    pub phone_title: &'static str,
    /// `{name}`: a web API the assistant proposes to connect waits for the person's decision (ADR-0089).
    pub api_title: &'static str,
    pub api_body: &'static str,
    /// A copy of data that cannot go on by itself (ADR-0243).
    pub copy_title: &'static str,
    pub copy_body: &'static str,
    /// The same of an MCP server, with `api_title` (ADR-0185).
    pub mcp_body: &'static str,
    /// `{name}`: a program the assistant wrote for an automation waits for approval (ADR-0066).
    pub script_title: &'static str,
    pub script_body: &'static str,
    /// `{name}`: a change the assistant proposes for an automation (ADR-0194).
    pub automation_proposal_title: &'static str,
    /// Its list of tasks was deleted.
    pub automation_list_gone: &'static str,
    /// The whole answer of an automation that has nothing new to say.
    pub nothing_new: &'static str,
    /// A request reached one of its limits and waits for the person to give it more (ADR-0098).
    pub limit_title: &'static str,
    /// `{request}`: the start of what was asked.
    pub limit_body: &'static str,
    /// What is answered when a request stopped before its end and its model said nothing (ADR-0244).
    pub stopped: StoppedTexts,
    /// What is told of the runs of an automation, besides their answers.
    pub automation: AutomationTexts,
    /// The words of the views of an answer, where it is written as text (ADR-0093).
    pub views: bragnan_views::Words,
    /// What the assistant says in chat apps (ADR-0101).
    pub chat: ChatTexts,
    /// Pushes to the mobile app carry no content (ADR-0033): this line only.
    pub mobile_title: &'static str,
    pub mobile_body: &'static str,
    /// Subject names of the themes, in the order of [`crate::subjects::THEMES`] (ADR-0068).
    pub themes: [&'static str; 9],
    /// A subject's digest has one new message.
    pub one_new: &'static str,
    /// `{n}`: a subject's digest has several new messages.
    pub many_new: &'static str,
    /// `{title}`: one thing that waits for the person is said again (ADR-0224).
    pub reminder_one: &'static str,
    /// `{n}`: the same for several at once.
    pub reminder_many: &'static str,
    pub reminder_last: &'static str,
    /// `{subject}`: the first line of a subject's digest.
    pub subject_digest_intro: &'static str,
    /// The page that hands the GitHub App's manifest to GitHub (ADR-0078).
    pub github_page_title: &'static str,
    pub github_page_body: &'static str,
    pub github_page_continue: &'static str,
    pub github_page_back: &'static str,
    /// `{repository}`: a review is asked of the person; the body is the pull request's title.
    pub github_review_title: &'static str,
    /// `{repository}`: an issue or pull request is assigned to the person; the body is its title.
    pub github_assigned_title: &'static str,
    /// `{repository}`: the person's GitHub login is mentioned; the body is the title.
    pub github_mentioned_title: &'static str,
    /// `{account}`: an installation was removed or suspended on GitHub.
    pub github_removed_title: &'static str,
    pub github_removed_body: &'static str,
    pub brief: BriefTexts,
    pub task: TaskTexts,
    pub goal: GoalTexts,
    pub files: FileTexts,
    pub call: CallTexts,
}

/// The folders where files go when nothing else says where (ADR-0228).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileTexts {
    pub made_folder: &'static str,
    pub sent_folder: &'static str,
}

/// A request that stopped before its end, for a person who reads it in any app.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoppedTexts {
    /// Why, by the reason kept with the request (`max_steps`, `budget_exceeded`…).
    pub at: BTreeMap<&'static str, &'static str>,
    /// After it.
    pub go_on: &'static str,
    /// `{budget}`, `{raise}`
    pub spending: &'static str,
    /// Whose budget it is: `instance`, `workspace`, `agent`, `role`, `request`, `own`.
    pub budgets: BTreeMap<&'static str, &'static str>,
    /// `day`, `week`, `month`.
    pub periods: BTreeMap<&'static str, &'static str>,
    /// Who can raise it, and where.
    pub raise_role: &'static str,
    pub raise_own: &'static str,
}

impl StoppedTexts {
    /// Why it stopped, and that it can go on. None: a reason that is not a stop.
    pub fn why(&self, reason: &str) -> Option<String> {
        Some(format!("{} {}", self.at.get(reason)?, self.go_on))
    }

    /// A budget that would be passed. `scope`: whose it is; `period`: what it is for.
    pub fn over(&self, scope: &str, period: &str) -> String {
        let whose = self.budgets.get(scope).or_else(|| self.budgets.get("own"));
        let whose = whose.copied().unwrap_or_default();
        let budget = match self.periods.get(period) {
            Some(p) if scope != "request" => format!("{whose} ({p})"),
            _ => whose.to_owned(),
        };
        let raise = match scope {
            "role" | "request" => self.raise_role,
            _ => self.raise_own,
        };
        fill(self.spending, &[("budget", &budget), ("raise", raise)])
    }
}

/// What is told of an automation by itself, wherever it is read: a chat app shows no name for a kind of
/// message, as the inbox does.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationTexts {
    /// `{reason}`
    pub failed: &'static str,
    /// The same for a reason that has no words.
    pub failed_somehow: &'static str,
    pub budget: &'static str,
    pub paused: &'static str,
    /// After the answer of a run that a limit stopped.
    pub stopped: &'static str,
    /// A program found something after its last wake of the day: `{n}`
    pub kept: &'static str,
    /// Why a run failed, by its code.
    pub reasons: BTreeMap<&'static str, &'static str>,
}

impl AutomationTexts {
    pub fn why(&self, code: &str) -> String {
        match self.reasons.get(code) {
            Some(reason) => fill(self.failed, &[("reason", reason)]),
            None => self.failed_somehow.to_owned(),
        }
    }
}

/// What the assistant is asked when it does a task by itself (ADR-0163): the request of the person, in their
/// language.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskTexts {
    /// `{title}`
    pub ask: &'static str,
    /// Before what the task says.
    pub notes: &'static str,
    /// Before its subtasks that are not done.
    pub steps: &'static str,
    /// Before its links.
    pub links: &'static str,
    /// The title of what is told when it can be read: `{title}`
    pub worked: &'static str,
    /// The same when it did not end: `{title}`
    pub unfinished: &'static str,
    pub unfinished_body: &'static str,
}

/// The turns of a goal (ADR-0193), as they are written in the conversation, and what is told of it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalTexts {
    /// The request of the first turn: `{goal}`
    pub begin: &'static str,
    /// The request of the turns after it: `{turn}`, `{turns}`, `{goal}`
    pub go_on: &'static str,
    /// How it is known to be reached: `{when}`
    pub when: &'static str,
    /// The titles of what is told: `{goal}`
    pub reached: &'static str,
    pub paused: &'static str,
    /// Its turns are used up.
    pub turns: &'static str,
    /// A turn failed, or could not be checked.
    pub failed: &'static str,
    /// When there is nothing else to say of a goal that is reached.
    pub see: &'static str,
}

/// The calls the assistant joins (ADR-0222): what it says there, and what the person is told.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallTexts {
    /// Its name in the call, short: `{name}`
    pub guest: &'static str,
    /// What it writes to everybody there: `{name}`
    pub hello: &'static str,
    /// Under the title of the file, before the words.
    /// The word before the number of a voice: “Voice 2”.
    pub voice: &'static str,
    pub written: &'static str,
    /// The request of the person that makes the notes: `{title}`
    pub notes: &'static str,
    /// The titles of what is told: `{title}`
    pub over: &'static str,
    pub silent: &'static str,
    pub not_joined: &'static str,
    /// Where the reason is.
    pub see: &'static str,
    pub no_room: &'static str,
    pub no_room_body: &'static str,
}

/// What the morning brief asks (ADR-0159): the request of the person, in their language.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BriefTexts {
    /// The name of the automation, and the title of the message that brings it.
    pub name: &'static str,
    /// Before the list of what it looks at.
    pub ask: &'static str,
    pub calendar: &'static str,
    pub tasks: &'static str,
    pub reminders: &'static str,
    pub mail: &'static str,
    pub inbox: &'static str,
    /// After the list.
    pub rules: &'static str,
    /// Before what the person's automations ask, told in the brief.
    pub together: &'static str,
    /// The notice that proposes to put them there: `{names}`.
    pub propose: &'static str,
}

/// What the assistant writes in a chat app by itself, besides its answers.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatTexts {
    pub not_linked: &'static str,
    pub bad_code: &'static str,
    /// The chat is linked to someone else.
    pub taken: &'static str,
    /// `{help}`: what to send for the commands; `{stop}`: to unlink.
    pub linked: &'static str,
    pub unlinked: &'static str,
    pub text_only: &'static str,
    pub bad_button: &'static str,
    pub approvals_off: &'static str,
    /// It uses the mouse and the keyboard of the person's computer: it could press the button itself.
    pub approvals_hands: &'static str,
    /// Before what a connected service asks. Answered in the app only.
    pub question: &'static str,
    /// The assistant asks the person's phone: only its app can answer.
    pub phone: &'static str,
    /// `{summary}`: what the assistant wants to do.
    pub asks: &'static str,
    /// `{summary}`
    pub waits: &'static str,
    /// Buttons: at most 20 characters (WhatsApp).
    pub allow: &'static str,
    pub deny: &'static str,
    pub allowed: &'static str,
    pub denied: &'static str,
    /// `{summary}`
    pub allowed_line: &'static str,
    /// `{summary}`
    pub denied_line: &'static str,
    /// The approval was answered elsewhere or expired.
    pub answered: &'static str,
    pub done: &'static str,
    pub stopped: &'static str,
    pub failed: &'static str,
    /// `{error}`
    pub failed_because: &'static str,
    /// Under numbered answers, where a chat app has no buttons.
    pub reply_number: &'static str,
    /// The chat is encrypted and the assistant cannot read it (Matrix).
    pub encrypted: &'static str,
    /// A sticker, a place…: what is read where files are.
    pub not_read: &'static str,
    /// `{max}` files at a time, `{count}` left out.
    pub too_many_files: &'static str,
    /// `{max}`: megabytes; `{url}`: the instance.
    pub file_too_big: &'static str,
    /// `{name}`: the file, or the chat app when it has none; `{url}`: the instance.
    pub file_failed: &'static str,
    /// `{url}`: where the voice is chosen.
    pub no_voice: &'static str,
    /// `{error}`
    pub voice_failed: &'static str,
    pub heard_nothing: &'static str,
    pub commands: CommandTexts,
}

/// The commands of the chat apps: their titles, and what Bragnan answers them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandTexts {
    /// The titles of the commands, for the menu of the chat apps.
    pub new: &'static str,
    pub stop: &'static str,
    pub status: &'static str,
    pub retry: &'static str,
    pub tasks: &'static str,
    pub agenda: &'static str,
    pub inbox: &'static str,
    pub model: &'static str,
    pub automations: &'static str,
    pub usage: &'static str,
    pub app: &'static str,
    /// `/here`, which connects a group.
    pub here: &'static str,
    pub here_private: &'static str,
    /// What `/here` answers in a group: what is answered there, then who reads it.
    pub group_all: &'static str,
    pub group_mention: &'static str,
    pub group_note: &'static str,
    pub group_topics: &'static str,
    /// `{all}`: the command.
    pub group_more: &'static str,
    /// `{mention}`: the command.
    pub group_less: &'static str,
    /// Everything is wanted, but the app only gives what mentions the assistant.
    pub group_deaf: &'static str,
    pub group_deaf_discord: &'static str,
    pub group_off: &'static str,
    /// `{here}`: the command that connects it.
    pub group_unknown: &'static str,
    pub group_taken: &'static str,
    /// What is answered in a group tied to a shared space. `{space}`: its name.
    pub group_space: &'static str,
    /// A command about the things of one person, in such a group.
    pub group_own: &'static str,
    pub help: &'static str,
    pub unlink: &'static str,
    /// The first line of the list of commands.
    pub can: &'static str,
    pub else_words: &'static str,
    /// `{help}`: the command that lists them.
    pub unknown: &'static str,
    pub fresh: &'static str,
    /// `{unlink}`: `/stop` unlinked a chat before.
    pub nothing_to_stop: &'static str,
    pub nothing_to_retry: &'static str,
    pub retried: &'static str,
    /// `{url}`: the address of the instance.
    pub open: &'static str,
    pub nothing_going: &'static str,
    pub going: &'static str,
    pub queued: &'static str,
    pub working: &'static str,
    pub waiting: &'static str,
    pub paused: &'static str,
    pub no_tasks: &'static str,
    pub for_today: &'static str,
    /// `{count}`
    pub others: &'static str,
    /// What opens a list of buttons: at most 20 characters (WhatsApp).
    pub mark_done: &'static str,
    /// `{title}`
    pub task_done: &'static str,
    pub no_events: &'static str,
    pub today: &'static str,
    pub tomorrow: &'static str,
    pub all_day: &'static str,
    pub no_unread: &'static str,
    /// `{count}`
    pub unread: &'static str,
    pub no_automations: &'static str,
    pub running_alone: &'static str,
    /// `{when}`: an hour, or a day and an hour.
    pub next: &'static str,
    /// `{cost}`
    pub spent: &'static str,
    /// `{count}`
    pub unpriced: &'static str,
    pub no_choice: &'static str,
    /// `{words}`: what was searched.
    pub no_model: &'static str,
    /// `{model}`
    pub model_now: &'static str,
    pub model_auto: &'static str,
    /// A button: at most 18 characters, after its emoji.
    pub model_by_itself: &'static str,
    /// `{model}`
    pub model_kept: &'static str,
    pub model_gone: &'static str,
    /// `{count}`, `{command}`: the command with words after it.
    pub model_search: &'static str,
}

/// One catalog per language of [`bragnan_core::locale::LOCALES`], in `messages/`. Their texts hold no
/// escape sequence, so they are read in place. Where a count changes the words of a language, its
/// texts are written so that it does not ("New messages: 3").
static CATALOGS: LazyLock<Vec<(&'static str, Texts)>> = LazyLock::new(|| {
    macro_rules! catalogs {
        ($($locale:literal)*) => {
            vec![$(($locale, read($locale, include_str!(concat!("../messages/", $locale, ".json"))))),*]
        };
    }
    catalogs!("en" "fr" "es" "it" "de" "nl" "pt" "sv" "da" "nb" "fi" "zh" "ja" "ko" "ar" "hi" "az" "hy" "ka" "tr" "ru" "uk")
});

/// The catalogs are part of the program and every one is read by a test: none can be invalid here.
#[allow(clippy::expect_used)]
fn read(locale: &str, json: &'static str) -> Texts {
    serde_json::from_str(json)
        .map_err(|e| format!("messages/{locale}.json: {e}"))
        .expect("a catalog of the server's texts")
}

/// The texts in a language, or in English when there is none for it.
pub fn texts(locale: &str) -> &'static Texts {
    let all = &*CATALOGS;
    all.iter()
        .find(|(l, _)| *l == locale)
        .map_or(&all[0].1, |(_, t)| t)
}

/// The name of a theme subject in the person's language ("Other" for an unknown key).
pub fn theme_name(locale: &str, key: &str) -> &'static str {
    let t = texts(locale);
    crate::subjects::THEMES
        .iter()
        .position(|k| *k == key)
        .map_or(t.themes[t.themes.len() - 1], |i| t.themes[i])
}

/// Replaces `{key}` placeholders.
pub fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::Value;

    fn holes(s: &str) -> Vec<String> {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(k, _)| k.to_string()))
            .collect();
        v.sort();
        v
    }

    fn source(locale: &str) -> Value {
        let path = format!("{}/messages/{locale}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn every_language_has_its_texts_with_the_same_placeholders() {
        let known: Vec<_> = bragnan_core::locale::codes().collect();
        let here: Vec<_> = CATALOGS.iter().map(|(l, _)| *l).collect();
        assert_eq!(here, known);

        let english = source("en");
        for locale in known {
            let texts = source(locale);
            let parts = |v: &'_ Value| {
                [
                    v.clone(),
                    v["views"].clone(),
                    v["chat"].clone(),
                    v["brief"].clone(),
                    v["task"].clone(),
                    v["stopped"].clone(),
                    v["stopped"]["at"].clone(),
                    v["stopped"]["budgets"].clone(),
                    v["stopped"]["periods"].clone(),
                    v["automation"].clone(),
                    v["automation"]["reasons"].clone(),
                    v["chat"]["commands"].clone(),
                ]
            };
            for (en, here) in parts(&english).iter().zip(parts(&texts)) {
                for (key, en) in en.as_object().unwrap() {
                    let Some(en) = en.as_str() else {
                        continue;
                    };
                    let text = here[key].as_str().unwrap();
                    assert!(!text.trim().is_empty(), "{locale}.{key}");
                    assert_eq!(holes(text), holes(en), "{locale}.{key}");
                }
            }
            // WhatsApp cuts what opens a list after 20 characters.
            let choose = texts["views"]["choose"].as_str().unwrap();
            assert!(choose.chars().count() <= 20, "{locale}: {choose}");
            // And reply buttons after 20 too.
            for button in ["allow", "deny"] {
                let label = texts["chat"][button].as_str().unwrap();
                assert!(label.chars().count() <= 20, "{locale}: {label}");
            }
            for (short, most) in [("mark_done", 20), ("model_by_itself", 18)] {
                let label = texts["chat"]["commands"][short].as_str().unwrap();
                assert!(label.chars().count() <= most, "{locale}: {label}");
            }
        }
    }

    #[test]
    fn texts_follow_the_language_and_fall_back_to_english() {
        assert_eq!(
            fill(texts("en").birthday_age, &[("name", "Ada"), ("age", "36")]),
            "Ada turns 36."
        );
        assert!(std::ptr::eq(texts("xx"), texts("en")));
        assert_eq!(theme_name("en", "reminders"), "Reminders");
        assert_eq!(theme_name("fr", "approvals"), "En attente de vous");
        assert_eq!(theme_name("en", "nope"), "Other");
    }

    #[test]
    fn a_stop_and_a_failure_are_said_in_words() {
        let t = &texts("en").stopped;
        assert_eq!(
            t.why("budget_exceeded").unwrap(),
            "I stopped at the limit of tokens for one request. Ask me to go on if you need more."
        );
        assert_eq!(t.why("concluded"), None);
        assert_eq!(
            t.over("role", "month"),
            "I stopped before going over a spending limit: the budget of your role (per month). An administrator can \
             raise it in Administration, Roles."
        );
        assert!(t.over("someone", "ever").contains("limit: your budget. It can"));
        let t = &texts("en").automation;
        assert_eq!(
            t.why("script_timeout"),
            "This run failed: the program took too long."
        );
        assert_eq!(t.why("provider_error"), t.failed_somehow);
    }
}
