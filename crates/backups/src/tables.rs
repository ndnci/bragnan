//! What a member's backup holds: every table of the database is here, or in [`LEFT_OUT`] with the reason why
//! it is not. A test compares both with the database, so that a new table cannot be forgotten.

/// Whose a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    /// It names the member; when it also names a workspace, only theirs counts.
    Member,
    /// It is in the member's own workspace.
    Workspace,
    /// It goes with a row of another table: its column, and that table.
    Row(&'static str, &'static str),
}

/// What putting back does to a row that is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// It becomes again what it was.
    AsItWas,
    /// It tells what happened: what is there stays, and only what was lost comes back.
    Kept,
}

#[derive(Debug, Clone, Copy)]
pub struct Table {
    pub name: &'static str,
    pub of: Of,
    pub again: Again,
    /// Only the rows this is true of, when others are of no use here.
    pub only: Option<&'static str>,
}

const fn t(name: &'static str, of: Of) -> Table {
    Table {
        name,
        of,
        again: Again::AsItWas,
        only: None,
    }
}

const fn told(name: &'static str, of: Of) -> Table {
    Table {
        name,
        of,
        again: Again::Kept,
        only: None,
    }
}

use Of::{Member, Row, Workspace};

/// In an order where a row comes after those it cannot do without.
pub const TABLES: &[Table] = &[
    t("contexts", Member),
    t("subjects", Member),
    t("secrets", Workspace),
    t("vault_sources", Workspace),
    t("card_limits", Row("card_id", "secrets")),
    t("purchase_rules", Member),
    t("model_providers", Member),
    t("model_choices", Member),
    t("model_routes", Member),
    t("media_routes", Member),
    t("voice_settings", Member),
    t("transcripts", Member),
    // The phrase and how it sounds, written as the engine writes sounds: no recording.
    t("wake_phrases", Member),
    // The member's own; those of the instance name nobody.
    t("ways_out", Member),
    // The member's own checks, as they wrote them.
    t("own_checks", Member),
    t("api_connections", Member),
    t("api_operations", Row("connection_id", "api_connections")),
    t("folders", Workspace),
    t("files", Workspace),
    t("file_versions", Row("file_id", "files")),
    t("note_links", Row("file_id", "files")),
    t("note_names", Row("file_id", "files")),
    t("file_comments", Row("file_id", "files")),
    t("file_favorites", Member),
    t("folder_favorites", Member),
    t("file_rules", Workspace),
    told("file_organize_actions", Workspace),
    // A private request leaves nothing behind, here neither.
    Table {
        only: Some("private IS NULL"),
        ..t("conversations", Member)
    },
    t("messages", Row("conversation_id", "conversations")),
    t("message_attachments", Row("message_id", "messages")),
    t("topic_corrections", Member),
    t("topic_guidance", Member),
    t("home_layouts", Member),
    t("homes", Member),
    // What somebody else connected to it is theirs.
    Table {
        only: Some("user_id = (SELECT h.user_id FROM homes h WHERE h.id = home_id)"),
        ..t("home_hubs", Row("home_id", "homes"))
    },
    t("home_devices", Row("home_id", "homes")),
    t("pages", Member),
    t("page_tiles", Row("page_id", "pages")),
    t("page_values", Member),
    t("page_value_pages", Row("value_id", "page_values")),
    t("page_tile_values", Row("tile_id", "page_tiles")),
    t("page_marks", Row("tile_id", "page_tiles")),
    t("page_turn_notices", Member),
    t("page_habits", Member),
    // An earlier picture is only there for the visitors of a page on the web.
    Table {
        only: Some("current"),
        ..t("page_pictures", Row("page_id", "pages"))
    },
    t("space_guidance", Workspace),
    t("automations", Member),
    t("automation_scripts", Row("automation_id", "automations")),
    t("automation_sign_ins", Row("automation_id", "automations")),
    t("automation_webhook_keys", Row("id", "automations")),
    told("automation_runs", Row("automation_id", "automations")),
    told("automation_proposals", Row("automation_id", "automations")),
    told("request_branches", Member),
    told("runs", Row("conversation_id", "conversations")),
    told("run_steps", Row("run_id", "runs")),
    told("run_events", Row("run_id", "runs")),
    told("run_turns", Row("run_id", "runs")),
    told("run_notes", Row("run_id", "runs")),
    told("run_checks", Row("run_id", "runs")),
    told("conversation_notes", Member),
    told("run_reports", Row("run_id", "runs")),
    told("run_words", Row("run_id", "runs")),
    told("answer_pictures", Row("run_id", "runs")),
    told("link_previews", Row("run_id", "runs")),
    told("run_files_gone", Row("run_id", "runs")),
    told("approvals", Row("run_id", "runs")),
    told("automation_permission_uses", Row("automation_id", "automations")),
    told("context_events", Row("context_id", "contexts")),
    t("sources", Member),
    t("chunks", Row("source_id", "sources")),
    t("entities", Member),
    t("people", Row("entity_id", "entities")),
    t("memory_items", Member),
    t("memory_mentions", Row("memory_id", "memory_items")),
    t("memory_tombstones", Member),
    t("relations", Row("from_id", "entities")),
    t("embeddings", Member),
    t("task_lists", Workspace),
    t("task_labels", Workspace),
    t("tasks", Workspace),
    t("task_label_links", Row("task_id", "tasks")),
    t("task_dependencies", Row("task_id", "tasks")),
    t("task_links", Row("task_id", "tasks")),
    t("task_reminders", Row("task_id", "tasks")),
    told("task_events", Row("task_id", "tasks")),
    t("data_tables", Workspace),
    t("data_fields", Row("table_id", "data_tables")),
    t("data_rows", Row("table_id", "data_tables")),
    t("data_views", Row("table_id", "data_tables")),
    t("data_pins", Member),
    told("data_row_events", Row("row_id", "data_rows")),
    // Going back starts nothing: a task the assistant was to do, or was doing, is only marked as left to it.
    Table {
        only: Some("state IN ('review', 'failed', 'stopped')"),
        ..told("task_works", Row("task_id", "tasks"))
    },
    // Going back starts nothing: a goal that was under way is left out, its conversation is not.
    Table {
        only: Some("state IN ('paused', 'reached', 'stopped')"),
        ..told("goals", Member)
    },
    told("goal_turns", Row("goal_id", "goals")),
    // What was learned from what they corrected by hand, in their files, their tasks and their emails.
    t("habits", Member),
    t("skills", Member),
    t("skill_files", Row("skill_id", "skills")),
    t("skill_versions", Row("skill_id", "skills")),
    told("skill_changes", Row("skill_id", "skills")),
    told("skill_uses", Row("skill_id", "skills")),
    t("skill_shipped", Member),
    // Which packs were added and what each one brought; what it brought is in its own table.
    t("packs", Member),
    t("pack_items", Row("pack_id", "packs")),
    t("app_installs", Member),
    t("app_secrets", Member),
    // Which of their connections each installed app uses.
    t("app_connections", Member),
    t("app_drafts", Member),
    // The calendar kept here only: those of other services stay as they are there.
    Table {
        only: Some("kind = 'local'"),
        ..t("calendar_accounts", Member)
    },
    t("calendar_calendars", Row("account_id", "calendar_accounts")),
    t("calendar_events", Row("calendar_id", "calendar_calendars")),
    // The contacts of a file: those of a service are read again from it.
    Table {
        only: Some("kind = 'file'"),
        ..t("contact_accounts", Member)
    },
    t("contacts", Row("account_id", "contact_accounts")),
    // The bank accounts of a statement file: the others are connected again, with a permission given at the bank.
    Table {
        only: Some("kind = 'file'"),
        ..t("bank_sources", Member)
    },
    t("bank_accounts", Row("source_id", "bank_sources")),
    t("bank_lines", Row("account_id", "bank_accounts")),
    t("health_days", Member),
    t("notification_settings", Member),
    t("notification_habits", Member),
    t("habit_answers", Member),
    t("browser_settings", Member),
    t("user_pictures", Member),
    // What each import brought: it says what there is to take away again.
    t("agent_import_items", Member),
];

const ACCOUNT: &str =
    "who the member is and how they sign in: going back would lock them out, or let someone back in";
const RIGHT: &str = "a right or a sharing: one taken back since must not come back by itself";
const LIVE: &str =
    "a connection to another service: its keys change with use, so an older copy no longer works";
const MONEY: &str = "what was spent, which happened";
const PASSING: &str = "of the moment only";
const EARLIER: &str =
    "what something was before: going back to a backup does the same, for everything at once";
const READ_AGAIN: &str =
    "what an API answered last, which is read again, and a yes that must not come back by itself";
const INSTANCE: &str = "of the instance, which its own backup holds";
const IMPORTS: &str =
    "an import keeps its archive: it says whether what it brought is there, before or after going back";
const OUTSIDE: &str = "the trace of what is kept outside of the database, where it still is as it is";

/// What a member's backup leaves as it is, and why.
pub const LEFT_OUT: &[(&str, &str)] = &[
    ("users", ACCOUNT),
    ("agents", ACCOUNT),
    ("user_identities", ACCOUNT),
    ("user_passkeys", ACCOUNT),
    ("user_recovery_codes", ACCOUNT),
    ("user_totp", ACCOUNT),
    ("sessions", ACCOUNT),
    ("session_refresh_tokens", ACCOUNT),
    ("api_tokens", ACCOUNT),
    ("device_pairings", ACCOUNT),
    // Each is a session of its own, and what was asked of it goes with it.
    ("computers", ACCOUNT),
    ("computer_orders", ACCOUNT),
    // Its words are gone once a request read them: how many were placed, and when.
    ("phone_calls", ACCOUNT),
    ("attended_calls", ACCOUNT),
    ("mobile_push_tokens", ACCOUNT),
    ("push_subscriptions", ACCOUNT),
    ("login_challenges", ACCOUNT),
    ("webauthn_challenges", ACCOUNT),
    ("bootstrap_tokens", ACCOUNT),
    ("oidc_states", ACCOUNT),
    ("saml_attempts", ACCOUNT),
    ("directory_keys", ACCOUNT),
    ("directory_accounts", ACCOUNT),
    ("directory_groups", ACCOUNT),
    ("directory_group_members", ACCOUNT),
    ("app_publisher_keys", ACCOUNT),
    ("memberships", RIGHT),
    ("workspaces", RIGHT),
    ("workspace_pictures", RIGHT),
    ("invitations", RIGHT),
    ("roles", RIGHT),
    ("group_roles", RIGHT),
    ("secret_shares", RIGHT),
    ("secret_grants", RIGHT),
    ("tool_policies", RIGHT),
    ("approval_grants", RIGHT),
    ("file_links", RIGHT),
    ("answer_links", RIGHT),
    ("public_apps", RIGHT),
    ("page_shares", RIGHT),
    ("home_shares", RIGHT),
    ("page_versions", EARLIER),
    ("public_pages", RIGHT),
    ("space_threads", RIGHT),
    ("space_thread_marks", RIGHT),
    ("space_automation_told", RIGHT),
    // Kept from a person until their next brief, a few hours at most.
    ("brief_answers", ACCOUNT),
    ("drive_shares", RIGHT),
    ("oauth_connections", LIVE),
    ("oauth_attempts", LIVE),
    ("mail_accounts", LIVE),
    ("mail_commands", LIVE),
    ("drives", LIVE),
    ("memory_folders", LIVE),
    ("memory_folder_files", LIVE),
    ("mcp_servers", LIVE),
    // The screens of those servers in answers, gone with them.
    ("mcp_pages", LIVE),
    ("mcp_screens", LIVE),
    ("mcp_watches", LIVE),
    ("github_accounts", LIVE),
    ("github_apps", LIVE),
    ("github_attempts", LIVE),
    ("github_deliveries", LIVE),
    ("github_draft_links", LIVE),
    ("github_installations", LIVE),
    ("chat_links", LIVE),
    ("chat_link_codes", LIVE),
    ("chat_choices", LIVE),
    ("chat_groups", LIVE),
    ("chat_places", LIVE),
    ("chat_prompts", LIVE),
    ("chat_received", LIVE),
    ("chat_runs", LIVE),
    ("chat_sends", LIVE),
    ("chat_subject_threads", LIVE),
    ("chat_updates", LIVE),
    ("browser_sites", LIVE),
    ("chatgpt_registrations", LIVE),
    ("platform_connections", LIVE),
    ("card_issuers", LIVE),
    ("bank_keys", LIVE),
    ("skill_sync", LIVE),
    ("issued_cards", MONEY),
    ("purchase_attempts", MONEY),
    ("usage_daily", MONEY),
    ("usage_records", MONEY),
    ("usage_retention", MONEY),
    ("teaching_costs", MONEY),
    ("budgets", MONEY),
    ("budget_alerts", MONEY),
    ("budget_reservations", MONEY),
    ("run_writing", PASSING),
    ("answer_live", READ_AGAIN),
    ("proposals", PASSING),
    // Found again at the next look over the memory.
    ("memory_nights", PASSING),
    ("memory_finds", PASSING),
    ("memory_tidy", PASSING),
    ("memory_tidy_seen", PASSING),
    ("browser_sessions", PASSING),
    // The last picture of a screen, gone when its request ends.
    // What is being written and is not saved: the file is there, as it was last saved.
    ("file_rooms", PASSING),
    ("file_room_changes", PASSING),
    ("computer_sights", PASSING),
    ("notifications", PASSING),
    ("notification_deliveries", PASSING),
    ("app_events", PASSING),
    ("data_copies", PASSING),
    ("data_copy_rows", PASSING),
    ("data_imports", PASSING),
    ("media_jobs", PASSING),
    ("agent_import_remotes", PASSING),
    ("jobs", PASSING),
    ("tries", PASSING),
    ("webhook_receipts", PASSING),
    ("webhook_deliveries", PASSING),
    ("app_requests", INSTANCE),
    ("app_publications", INSTANCE),
    ("app_packages", INSTANCE),
    ("app_blocks", INSTANCE),
    ("app_registry_state", INSTANCE),
    ("audit_log", INSTANCE),
    ("backup_runs", INSTANCE),
    ("blocks_met", INSTANCE),
    ("server_disk_readings", INSTANCE),
    ("host_strain", INSTANCE),
    ("install_count", INSTANCE),
    ("trace_cursor", INSTANCE),
    ("instance_domains", INSTANCE),
    ("other_domain_calls", INSTANCE),
    ("instance_keys", INSTANCE),
    ("instance_kits", INSTANCE),
    ("instance_mail", INSTANCE),
    ("instance_options", INSTANCE),
    ("instance_settings", INSTANCE),
    ("local_model_installs", INSTANCE),
    ("maintenance", INSTANCE),
    ("model_prices", INSTANCE),
    ("python_runtime_status", INSTANCE),
    ("registry_index", INSTANCE),
    ("registry_submissions", INSTANCE),
    ("security_checks", INSTANCE),
    ("storage_backends", INSTANCE),
    ("storage_migration_items", INSTANCE),
    ("storage_migrations", INSTANCE),
    ("storage_orphans", INSTANCE),
    ("tenants", INSTANCE),
    ("update_status", INSTANCE),
    ("instance_versions", INSTANCE),
    ("worker_heartbeats", INSTANCE),
    ("agent_imports", IMPORTS),
    ("agent_import_pieces", IMPORTS),
    ("kept_files", OUTSIDE),
    ("member_backups", OUTSIDE),
    ("member_backup_objects", OUTSIDE),
    ("member_restores", OUTSIDE),
    ("own_addresses", OUTSIDE),
    ("robots", OUTSIDE),
    ("teachings", OUTSIDE),
    ("teaching_examples", OUTSIDE),
    ("trainings", OUTSIDE),
    ("training_predictions", OUTSIDE),
    ("workshops", OUTSIDE),
    ("workshop_packages", OUTSIDE),
    ("workshop_removals", OUTSIDE),
    ("workshop_snapshots", OUTSIDE),
];

/// A name or a place that only one row may have: two rows that exchanged theirs since the backup would be in
/// each other's way. Those that change step aside first, with this, or go for an instant (`None`: nothing
/// else names them).
pub const ASIDE: &[(&str, Option<&str>)] = &[
    ("api_connections", Some("slug = left(md5(id::text), 16)")),
    ("data_fields", Some("name = id::text, key = 'x' || md5(id::text)")),
    ("files", Some("name = id::text")),
    ("folders", Some("name = id::text, role = NULL")),
    ("home_layouts", Some("name = id::text, settings = id::text")),
    ("media_routes", None),
    ("memory_items", Some("fact_key = NULL")),
    ("model_providers", Some("is_default = false")),
    ("model_routes", None),
    ("page_pictures", Some("current = false")),
    ("people", Some("is_self = false")),
    ("skills", Some("name = id::text")),
    ("sources", Some("content_hash = md5(id::text) || md5(id::text)")),
    ("task_labels", Some("name = id::text")),
    ("tasks", Some("repeated_from = NULL")),
];

/// A column that goes with a link: one is empty when the other is.
pub const TIED: &[(&str, &str, &str)] = &[
    ("secrets", "source_id", "source_ref"),
    ("page_pictures", "file_id", "bytes"),
];

/// What a row cannot do without, whatever the database says of its columns.
pub const NEEDS: &[(&str, &str)] = &[(
    "model_providers",
    "(b.kind <> 'chatgpt' OR EXISTS (SELECT 1 FROM public.oauth_connections f WHERE f.id = b.oauth_connection_id))",
)];

pub fn table(name: &str) -> Option<&'static Table> {
    TABLES.iter().find(|t| t.name == name)
}
