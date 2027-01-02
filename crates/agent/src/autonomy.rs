//! How much the assistant does without asking (ADR-0097).
//!
//! An instance says it for the people who run it and for the others, and a role of the instance may
//! say otherwise. Where the assistant is careful, every rule of ADR-0009 stands. Where it is free, it
//! acts without asking, except for what stays on a short list that an administrator can shorten.
//!
//! A mode is a set of these settings, chosen at once: it is compared with what is set, never kept,
//! so it cannot say something else than what applies.

use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::config::LearningRule;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::tools::{Risk, ToolDef};

/// What an action puts at stake, beyond its risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stake {
    /// It spends money.
    Pay,
    /// It uses a password, a key or a card of the vault.
    Reveal,
    /// It deletes for good.
    Erase,
    /// The answer has to be the person's: it changes what the assistant may do (ADR-0091) or a setting
    /// for everyone (ADR-0111), it reaches their own computer (ADR-0144), it calls somebody (ADR-0205), it changes a
    /// page that others see (ADR-0270) or who is in a shared space (ADR-0292), it opens a way into their home
    /// (ADR-0310), or asking them is all it does. No setting answers for them.
    Person,
}

/// What a call of `def` puts at stake. `args` is absent when the tool is described, not called.
pub fn stake(def: &ToolDef, args: Option<&Value>) -> Option<Stake> {
    let arg = |name: &str| args.and_then(|a| a[name].as_str());
    match def.name {
        "request_feature" | crate::tools::instance_settings::CHANGE | crate::tools::browser::HANDOVER => {
            Some(Stake::Person)
        }
        // Their own computer: what they chose there answers, never a setting of the instance (ADR-0144).
        crate::tools::computer::COMPUTER_FILES
        | crate::tools::computer::COMPUTER_CHANGE
        | crate::tools::computer::COMPUTER_RUN
        | crate::tools::computer::COMPUTER_CODE
        | crate::tools::computer::COMPUTER_LOOK
        | crate::tools::computer::COMPUTER_ACT
        | crate::tools::my_browser::READ
        | crate::tools::my_browser::ACT
        // Their old server too: what they chose when they gave its key (ADR-0181).
        | crate::tools::old_server::CHANGE => Some(Stake::Person),
        // What is followed from then on in a whole topic is never decided without them (ADR-0257).
        crate::tools::memory::INSTRUCT => Some(Stake::Person),
        // Somebody is spoken to in their name (ADR-0205).
        crate::tools::phone::CALL | crate::tools::meetings::JOIN => Some(Stake::Person),
        // Who gets in a space, or out of it, is theirs to say (ADR-0292).
        crate::tools::spaces::PEOPLE => Some(Stake::Person),
        // What others see of the person, on the web too (ADR-0270).
        crate::tools::pages::CHANGE | crate::tools::pages::DATA
            if args.is_some_and(|a| a[crate::tools::pages::SEEN] == true) =>
        {
            Some(Stake::Person)
        }
        // A way into their home is opened by nobody else (ADR-0310), whichever tool would do it.
        crate::tools::homes::COMMAND => crate::tools::homes::stake(args),
        crate::tools::apis::WRITE if arg("path").is_some_and(crate::tools::homes::opens_a_way_in) => {
            Some(Stake::Person)
        }
        "call_api" if args.is_some_and(crate::tools::credentials::opens_a_way_in) => Some(Stake::Person),
        "card_issue" => Some(Stake::Pay),
        "browser_act" if arg("action") == Some("pay") => Some(Stake::Pay),
        "find_credentials" if arg("for") == Some("payment") => Some(Stake::Pay),
        "find_credentials" => Some(Stake::Reveal),
        "delete_task"
        | crate::tools::tables::DELETE
        | "forget_memory"
        | "drive_delete"
        | "calendar_delete_event"
        | "api_remove"
        | crate::tools::mcp_servers::REMOVE
        | crate::erase::DELETE_REQUESTS => Some(Stake::Erase),
        crate::tools::things::DELETE => crate::tools::things::stake(args),
        "api_write" if arg("method") == Some("DELETE") => Some(Stake::Erase),
        "call_api" if arg("method") == Some("DELETE") => Some(Stake::Erase),
        crate::tools::training::MANAGE if arg("action") == Some("delete") => Some(Stake::Erase),
        "workshop_manage" if matches!(arg("action"), Some("reset" | "restore")) => Some(Stake::Erase),
        // An app or an MCP server says that this action cannot be undone; so is anything new that
        // asks every time, until it is written here.
        name if def.risk == Risk::Critical && !ASKED_ELSEWHERE.contains(&name) => Some(Stake::Erase),
        _ => None,
    }
}

/// Built-in tools that ask every time where the assistant is careful, and that it uses by itself
/// where it is free: they send, publish, install or run something.
pub const ASKED_ELSEWHERE: [&str; 8] = [
    "mail_send",
    "addresses_send",
    "browser_act",
    "run_skill_script",
    "app_draft_install",
    "app_draft_publish",
    "app_catalog_install",
    "skill_publish",
];

/// What applies to the person of a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct Autonomy {
    pub free: bool,
    pub ask_pay: bool,
    pub ask_reveal: bool,
    pub ask_erase: bool,
    pub ask_outside: bool,
    pub ask_open: bool,
}

impl Autonomy {
    /// Every rule of ADR-0009, as before this setting existed.
    pub const CAREFUL: Autonomy = Autonomy {
        free: false,
        ask_pay: true,
        ask_reveal: true,
        ask_erase: true,
        ask_outside: true,
        ask_open: true,
    };

    /// Whether `stake` asks where the assistant is free.
    pub fn asks(&self, stake: Stake) -> bool {
        match stake {
            Stake::Pay => self.ask_pay,
            Stake::Reveal => self.ask_reveal,
            Stake::Erase => self.ask_erase,
            Stake::Person => true,
        }
    }

    /// Whether a call that would run asks once the request has read outside content (ADR-0039):
    /// what leaves the instance, and, where the assistant is free, everything that would ask every
    /// time elsewhere, such as installing an app. A call that only `opens` an address has a setting of
    /// its own (ADR-0109).
    pub fn asks_after_reading(&self, def: &ToolDef, opens: bool) -> bool {
        use crate::tools::Effect;
        if self.free && opens {
            self.ask_open
        } else if self.free {
            self.ask_outside && (def.effect == Effect::External || def.risk == Risk::Critical)
        } else {
            def.effect == Effect::External
        }
    }
}

impl Autonomy {
    /// Whether a call that stays on a site the request opened is excused from asking (ADR-0039). Not
    /// one that would ask every time elsewhere and that nothing else asks about here: a page could have
    /// a file of the person sent to itself.
    pub fn excused_on_site(&self, def: &ToolDef, stake: Option<Stake>) -> bool {
        !(self.free && def.risk == Risk::Critical && stake.is_none())
    }
}

/// What applies to the person of the transaction.
pub async fn mine(tx: &mut Tx) -> Result<Autonomy, Error> {
    Ok(sqlx::query_as("SELECT * FROM app_autonomy()")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .unwrap_or(Autonomy::CAREFUL))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AutonomyLevel)]
pub enum Level {
    /// It asks before every sensitive action.
    Careful,
    /// It acts, and asks only for what is on the list.
    Free,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Careful => "careful",
            Level::Free => "free",
        }
    }
}

/// What the instance says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutonomySettings)]
pub struct Settings {
    /// For those whose role opens a part of Administration.
    pub admins: Level,
    /// For everyone else.
    pub others: Level,
    /// Where the assistant is free, it still asks before paying.
    pub ask_pay: bool,
    /// … before using a password, a key or a card of the vault.
    pub ask_reveal: bool,
    /// … before deleting for good.
    pub ask_erase: bool,
    /// … before sending something out, or installing something, in a request that has read a web
    /// page, an email or a file from outside.
    pub ask_outside: bool,
    /// … before opening, in such a request, an address that nobody gave it: neither the person nor what
    /// it read.
    pub ask_open: bool,
}

/// Settings chosen at once, at installation or later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AutonomyMode)]
pub enum Mode {
    Careful,
    FreeForAdmins,
    Free,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Careful, Mode::FreeForAdmins, Mode::Free];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "careful" => Some(Mode::Careful),
            "free_for_admins" => Some(Mode::FreeForAdmins),
            "free" => Some(Mode::Free),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Careful => "careful",
            Mode::FreeForAdmins => "free_for_admins",
            Mode::Free => "free",
        }
    }

    /// What the mode sets. The list of what always asks is whole in every mode.
    pub fn settings(self) -> Settings {
        let (admins, others) = match self {
            Mode::Careful => (Level::Careful, Level::Careful),
            Mode::FreeForAdmins => (Level::Free, Level::Careful),
            Mode::Free => (Level::Free, Level::Free),
        };
        Settings {
            admins,
            others,
            ask_pay: true,
            ask_reveal: true,
            ask_erase: true,
            ask_outside: true,
            ask_open: true,
        }
    }

    /// Whether the mode also opens the features of the code sandbox that reach further: internet
    /// access, the browser and the workshop (ADR-0045, ADR-0090).
    pub fn opens_features(self) -> bool {
        self != Mode::Careful
    }

    /// What the assistant does with what it learns (ADR-0108): a mode puts it back on following how
    /// free the assistant is with each person.
    pub fn learning(self) -> LearningRule {
        LearningRule::ByMode
    }
}

impl Settings {
    /// The mode these settings are, unless somebody changed one of them since.
    pub fn mode(&self) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.settings() == *self)
    }
}

pub async fn read(tx: &mut Tx) -> Result<Settings, Error> {
    let row: Option<(String, String, bool, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT autonomy_admins, autonomy_others, ask_pay, ask_reveal, ask_erase, ask_outside, ask_open
           FROM instance_settings",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let level = |s: &str| if s == "free" { Level::Free } else { Level::Careful };
    Ok(row.map_or(Mode::Careful.settings(), |r| Settings {
        admins: level(&r.0),
        others: level(&r.1),
        ask_pay: r.2,
        ask_reveal: r.3,
        ask_erase: r.4,
        ask_outside: r.5,
        ask_open: r.6,
    }))
}

/// Saves what applies to everyone, at once. For those whose role covers what Bragnan may do; the
/// database refuses the others.
pub async fn save(tx: &mut Tx, scope: Scope, to: Settings) -> Result<(), Error> {
    let before = read(tx).await?;
    if before == to {
        return Ok(());
    }
    sqlx::query("SELECT set_instance_autonomy($1, $2, $3, $4, $5, $6, $7)")
        .bind(to.admins.as_str())
        .bind(to.others.as_str())
        .bind(to.ask_pay)
        .bind(to.ask_reveal)
        .bind(to.ask_erase)
        .bind(to.ask_outside)
        .bind(to.ask_open)
        .execute(&mut **tx)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("42501") => Capability::Features.refusal(),
                _ => db_err(e),
            },
        )?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("instance"),
            metadata: json!({
                "mode": to.mode().map_or("custom", Mode::as_str),
                "admins": to.admins.as_str(),
                "others": to.others.as_str(),
                "ask_pay": to.ask_pay,
                "ask_reveal": to.ask_reveal,
                "ask_erase": to.ask_erase,
                "ask_outside": to.ask_outside,
                "ask_open": to.ask_open,
            }),
            ..AuditEntry::new("admin.autonomy.changed", "success")
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_is_recognised_until_one_of_its_settings_changes() {
        for m in Mode::ALL {
            assert_eq!(m.settings().mode(), Some(m));
            assert_eq!(Mode::parse(m.as_str()), Some(m));
            let s = m.settings();
            assert!(s.ask_pay && s.ask_reveal && s.ask_erase && s.ask_outside && s.ask_open);
        }
        let mut changed = Mode::Free.settings();
        changed.ask_erase = false;
        assert_eq!(changed.mode(), None);
    }

    #[test]
    fn the_installer_names_the_same_modes() {
        assert_eq!(bragnan_core::config::INSTALL_MODES, Mode::ALL.map(|m| m.as_str()));
    }
}
