//! Worker library: job handlers and the periodic maintenance scheduler.

pub mod app_jobs;
pub mod auto_updates;
pub mod automation_jobs;
pub mod bank_jobs;
pub mod calendar_jobs;
pub mod call_jobs;
pub mod chat_jobs;
pub mod contact_jobs;
pub mod copy_jobs;
pub mod disk_jobs;
pub mod file_jobs;
pub mod github_jobs;
pub mod host;
pub mod install_count;
pub mod mail_jobs;
pub mod maintenance;
pub mod memory_jobs;
pub mod model_jobs;
pub mod notify_jobs;
pub mod sandbox_jobs;
pub mod server_jobs;
pub mod service_jobs;
pub mod sound;
pub mod table_jobs;
pub mod task_jobs;
pub mod traces;
pub mod training_jobs;
pub mod updates;
pub mod vault_jobs;
pub mod workshop_jobs;

use std::time::Duration;

use bragnan_queue::{NewJob, Queue};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

pub const MAINTENANCE_QUEUE: &str = "maintenance";
pub const DEFAULT_QUEUE: &str = "default";

/// Enqueues periodic maintenance jobs. Idempotency keys (one per period) make this safe with
/// several worker replicas and across restarts: each period runs exactly one job.
pub async fn run_maintenance_schedule(queue: Queue, shutdown: CancellationToken) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    let mut started = true;
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tick.tick() => {}
        }
        // Several things happen once, at the start of this process.
        let first = std::mem::take(&mut started);
        let now = OffsetDateTime::now_utc();
        let hour_key = format!(
            "{}-{:02}-{:02}T{:02}",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour()
        );
        let job = NewJob::new(MAINTENANCE_QUEUE, maintenance::PURGE_KIND, serde_json::json!({}))
            .idempotency_key(format!("purge:{hour_key}"))
            .max_attempts(3);
        if let Err(e) = queue.enqueue(job).await {
            tracing::warn!(error = %e, "could not schedule maintenance");
        }
        // Private conversations go within five minutes of their time.
        let private = NewJob::new(
            MAINTENANCE_QUEUE,
            maintenance::PRIVATE_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("private:{}", now.unix_timestamp() / 300))
        .max_attempts(2);
        if let Err(e) = queue.enqueue(private).await {
            tracing::warn!(error = %e, "could not schedule the deletion of private conversations");
        }
        // Connected password managers' items, listed again every hour (ADR-0048).
        let sources = NewJob::new(
            DEFAULT_QUEUE,
            vault_jobs::SYNC_SOURCES_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("vault.sources:{hour_key}"))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(sources).await {
            tracing::warn!(error = %e, "could not schedule the password manager sync");
        }
        // Virtual cards whose purchase is over, closed at their issuer every minute (ADR-0079).
        let cards = NewJob::new(DEFAULT_QUEUE, vault_jobs::CLOSE_CARDS_KIND, serde_json::json!({}))
            .idempotency_key(format!("vault.cards_close:{}", now.unix_timestamp() / 60))
            .priority(5)
            .max_attempts(2);
        if let Err(e) = queue.enqueue(cards).await {
            tracing::warn!(error = %e, "could not schedule closing virtual cards");
        }
        // The Python app runtime, kept in step with the administrators' switch (ADR-0049).
        let python = NewJob::new(
            DEFAULT_QUEUE,
            app_jobs::PYTHON_RUNTIME_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("apps.python_runtime:{hour_key}"))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(python).await {
            tracing::warn!(error = %e, "could not schedule the Python runtime check");
        }
        // The sandbox's images pulled on demand, kept in step with the switches (ADR-0045).
        let build_image = NewJob::new(
            DEFAULT_QUEUE,
            sandbox_jobs::BUILD_IMAGE_KIND,
            serde_json::json!({}),
        )
        // Once at the start too: an update or an installation of the sandbox was perhaps just made.
        .idempotency_key(if first {
            format!("sandbox.build_image:start:{}", now.unix_timestamp() / 60)
        } else {
            format!("sandbox.build_image:{hour_key}")
        })
        // The sandbox often starts at the same time as the worker, and is not there yet.
        .max_attempts(5);
        if let Err(e) = queue.enqueue(build_image).await {
            tracing::warn!(error = %e, "could not schedule the sandbox images check");
        }
        // Homes of workshops started over, or of people deleted (ADR-0090).
        let homes = NewJob::new(DEFAULT_QUEUE, workshop_jobs::REMOVALS_KIND, serde_json::json!({}))
            .idempotency_key(format!("workshop.removals:{hour_key}"))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(homes).await {
            tracing::warn!(error = %e, "could not schedule the removal of workshops");
        }
        // The skills the agents learned, looked over once a week (ADR-0095).
        let (year, week, _) = now.to_iso_week_date();
        let learned = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::learning::REVIEW_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("learning.review:{year}-{week}"))
        .max_attempts(3);
        if let Err(e) = queue.enqueue(learned).await {
            tracing::warn!(error = %e, "could not schedule the review of learned skills");
        }
        // The memory of the people whose night has come where they are, every hour (ADR-0256).
        let nights = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::memory_night::NIGHT_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("memory.night:{hour_key}"))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(nights).await {
            tracing::warn!(error = %e, "could not schedule the nights of the memories");
        }
        // How the instance is set up, once a week (ADR-0198).
        let security = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::security_check::KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("security.check:{year}-{week}"))
        .max_attempts(3);
        if let Err(e) = queue.enqueue(security).await {
            tracing::warn!(error = %e, "could not schedule the security check");
        }
        // Automations that could be better, or that keep failing, every hour (ADR-0194).
        let care = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::automation_care::FIND_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("automations.care:{}", now.unix_timestamp() / 3600))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(care).await {
            tracing::warn!(error = %e, "could not schedule the look over the automations");
        }
        // Embedding catch-up every two minutes.
        let sweep = NewJob::new(
            bragnan_agent::memory::MEMORY_QUEUE,
            bragnan_agent::memory::SWEEP_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("memory.sweep:{}", now.unix_timestamp() / 120))
        .max_attempts(2);
        if let Err(e) = queue.enqueue(sweep).await {
            tracing::warn!(error = %e, "could not schedule the memory sweep");
        }
        // Folders kept in the memory, every five minutes (ADR-0190; only those whose time has come).
        let folders = NewJob::new(
            bragnan_agent::memory::MEMORY_QUEUE,
            memory_jobs::FOLDERS_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("memory.folders:{}", now.unix_timestamp() / 300))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(folders).await {
            tracing::warn!(error = %e, "could not schedule the folders kept in the memory");
        }
        // Due reminders, every minute.
        let reminders = NewJob::new(DEFAULT_QUEUE, task_jobs::REMINDERS_KIND, serde_json::json!({}))
            .idempotency_key(format!("tasks.reminders:{}", now.unix_timestamp() / 60))
            .priority(5)
            .max_attempts(3);
        if let Err(e) = queue.enqueue(reminders).await {
            tracing::warn!(error = %e, "could not schedule reminders");
        }
        // Tasks left to the assistant, every minute (ADR-0163; a no-op when nobody left one).
        let alone = NewJob::new(DEFAULT_QUEUE, task_jobs::ALONE_KIND, serde_json::json!({}))
            .idempotency_key(format!("tasks.alone:{}", now.unix_timestamp() / 60))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(alone).await {
            tracing::warn!(error = %e, "could not schedule the tasks left to the assistant");
        }
        // Goals the assistant keeps at, every minute (ADR-0193; a no-op when nobody gave one).
        let goals = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::goals::TICK_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("goals.tick:{}", now.unix_timestamp() / 60))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(goals).await {
            tracing::warn!(error = %e, "could not schedule the goals of the assistant");
        }
        // Email and Web Push deliveries, every minute.
        let deliver = NewJob::new(DEFAULT_QUEUE, notify_jobs::DELIVER_KIND, serde_json::json!({}))
            .idempotency_key(format!("notify.deliver:{}", now.unix_timestamp() / 60))
            .priority(5)
            .max_attempts(2);
        if let Err(e) = queue.enqueue(deliver).await {
            tracing::warn!(error = %e, "could not schedule notification delivery");
        }
        // Automations: due schedules, events, queued runs and finished agent runs, every minute.
        let automations = NewJob::new(DEFAULT_QUEUE, automation_jobs::TICK_KIND, serde_json::json!({}))
            .idempotency_key(format!("automations.tick:{}", now.unix_timestamp() / 60))
            .priority(5)
            .max_attempts(2);
        if let Err(e) = queue.enqueue(automations).await {
            tracing::warn!(error = %e, "could not schedule automations");
        }
        // What happened in the connected services, every minute (only those whose time has come).
        let events = NewJob::new(DEFAULT_QUEUE, service_jobs::EVENTS_KIND, serde_json::json!({}))
            .idempotency_key(format!("mcp.events:{}", now.unix_timestamp() / 60))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(events).await {
            tracing::warn!(error = %e, "could not schedule the events of connected services");
        }
        // Commands by email, every two minutes (a no-op without accounts that accept them).
        let mail = NewJob::new(DEFAULT_QUEUE, mail_jobs::COMMANDS_KIND, serde_json::json!({}))
            .idempotency_key(format!("mail.commands:{}", now.unix_timestamp() / 120))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(mail).await {
            tracing::warn!(error = %e, "could not schedule email commands");
        }
        // Calendar sync, every two minutes (only the accounts whose time has come).
        let calendars = NewJob::new(DEFAULT_QUEUE, calendar_jobs::SYNC_KIND, serde_json::json!({}))
            .idempotency_key(format!("calendar.sync:{}", now.unix_timestamp() / 120))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(calendars).await {
            tracing::warn!(error = %e, "could not schedule calendar sync");
        }
        // Address books, every five minutes (only those whose time has come).
        let contacts = NewJob::new(DEFAULT_QUEUE, contact_jobs::SYNC_KIND, serde_json::json!({}))
            .idempotency_key(format!("contacts.sync:{}", now.unix_timestamp() / 300))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(contacts).await {
            tracing::warn!(error = %e, "could not schedule the reading of address books");
        }
        // Bank accounts, every five minutes (only the sources whose time has come).
        let banks = NewJob::new(DEFAULT_QUEUE, bank_jobs::SYNC_KIND, serde_json::json!({}))
            .idempotency_key(format!("bank.sync:{}", now.unix_timestamp() / 300))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(banks).await {
            tracing::warn!(error = %e, "could not schedule the reading of bank accounts");
        }
        // App drafts stored on GitHub, every minute (ADR-0078; a no-op without linked drafts).
        let drafts = NewJob::new(
            DEFAULT_QUEUE,
            github_jobs::PUSH_DRAFTS_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("github.push_drafts:{}", now.unix_timestamp() / 60))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(drafts).await {
            tracing::warn!(error = %e, "could not schedule the GitHub draft pushes");
        }
        // What the catalog decided about the apps and skills people sent, every five minutes (ADR-0065;
        // each one is asked about less and less often, and nothing leaves when none waits).
        let publications = NewJob::new(DEFAULT_QUEUE, app_jobs::PUBLICATIONS_KIND, serde_json::json!({}))
            .idempotency_key(format!("apps.publications_check:{}", now.unix_timestamp() / 300))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(publications).await {
            tracing::warn!(error = %e, "could not schedule the check of publications");
        }
        // The new versions of the apps and skills people use, twice a day.
        let versions = NewJob::new(DEFAULT_QUEUE, app_jobs::NEW_VERSIONS_KIND, serde_json::json!({}))
            .idempotency_key(format!("apps.new_versions:{}", now.unix_timestamp() / 43_200))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(versions).await {
            tracing::warn!(error = %e, "could not schedule the look at new versions of apps");
        }
        // Malware scans of new files, every minute (a no-op without a scanner).
        let scan = NewJob::new(DEFAULT_QUEUE, file_jobs::SCAN_KIND, serde_json::json!({}))
            .idempotency_key(format!("files.scan:{}", now.unix_timestamp() / 60))
            .max_attempts(2);
        if let Err(e) = queue.enqueue(scan).await {
            tracing::warn!(error = %e, "could not schedule file scans");
        }
        // Storage migrations: copy and verify objects, every minute.
        let migrate = NewJob::new(MAINTENANCE_QUEUE, file_jobs::MIGRATE_KIND, serde_json::json!({}))
            .idempotency_key(format!("files.migrate:{}", now.unix_timestamp() / 60))
            .max_attempts(2);
        if let Err(e) = queue.enqueue(migrate).await {
            tracing::warn!(error = %e, "could not schedule storage migrations");
        }
        // The names written in notes from before, every five minutes (a no-op once all are read).
        let links = NewJob::new(MAINTENANCE_QUEUE, file_jobs::LINKS_KIND, serde_json::json!({}))
            .idempotency_key(format!("files.links:{}", now.unix_timestamp() / 300))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(links).await {
            tracing::warn!(error = %e, "could not schedule the reading of notes");
        }
        // The day new pictures were taken, every minute (a no-op once all are read).
        let dates = NewJob::new(MAINTENANCE_QUEUE, file_jobs::DATES_KIND, serde_json::json!({}))
            .idempotency_key(format!("files.dates:{}", now.unix_timestamp() / 60))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(dates).await {
            tracing::warn!(error = %e, "could not schedule the reading of pictures");
        }
        // Expired trash and orphaned objects, every quarter of an hour.
        let purge = NewJob::new(MAINTENANCE_QUEUE, file_jobs::PURGE_KIND, serde_json::json!({}))
            .idempotency_key(format!("files.purge:{}", now.unix_timestamp() / 900))
            .max_attempts(3);
        if let Err(e) = queue.enqueue(purge).await {
            tracing::warn!(error = %e, "could not schedule the file purge");
        }
        // A version that has just been installed looks at the list for itself, once.
        if first && let Err(e) = updates::check_new_version(&queue).await {
            tracing::warn!(error = %e, "could not schedule the update check of this version");
        }
        // Release manifest, every six hours (a no-op unless update checks are set up).
        let updates = NewJob::new(MAINTENANCE_QUEUE, updates::CHECK_KIND, serde_json::json!({}))
            .idempotency_key(format!("updates.check:{}", now.unix_timestamp() / 21_600))
            .max_attempts(2);
        if let Err(e) = queue.enqueue(updates).await {
            tracing::warn!(error = %e, "could not schedule the update check");
        }
        // Updates that install themselves, at the hour chosen (ADR-0121).
        let by_itself = NewJob::new(MAINTENANCE_QUEUE, auto_updates::AUTO_KIND, serde_json::json!({}))
            .idempotency_key(format!("updates.auto:{}", now.unix_timestamp() / 600))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(by_itself).await {
            tracing::warn!(error = %e, "could not schedule the automatic update");
        }
        // The count of installations, once a week and after an update, where an administrator said yes (ADR-0125).
        let count = NewJob::new(
            MAINTENANCE_QUEUE,
            install_count::COUNT_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("installs.count:{}", now.unix_timestamp() / 3_600))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(count).await {
            tracing::warn!(error = %e, "could not schedule the count of installations");
        }
        // What fills the disk, four times a day (ADR-0150).
        let disk = NewJob::new(MAINTENANCE_QUEUE, disk_jobs::DISK_KIND, serde_json::json!({}))
            .idempotency_key(format!("server.disk:{}", now.unix_timestamp() / disk_jobs::EVERY))
            .max_attempts(1);
        if let Err(e) = queue.enqueue(disk).await {
            tracing::warn!(error = %e, "could not schedule the reading of the disk");
        }
        // The nightly backup, once a day (a no-op unless an administrator turned it on).
        if now.hour() == server_jobs::NIGHTLY_HOUR {
            let backup = NewJob::new(
                MAINTENANCE_QUEUE,
                server_jobs::NIGHTLY_BACKUP_KIND,
                serde_json::json!({}),
            )
            .idempotency_key(format!("server.backup.nightly:{}", now.unix_timestamp() / 86_400))
            .max_attempts(3);
            if let Err(e) = queue.enqueue(backup).await {
                tracing::warn!(error = %e, "could not schedule the nightly backup");
            }
        }
        // The instance's domains, looked up again once a day (ADR-0075).
        if now.hour() == server_jobs::DOMAINS_HOUR {
            let domains = NewJob::new(
                MAINTENANCE_QUEUE,
                server_jobs::DOMAINS_RECHECK_KIND,
                serde_json::json!({}),
            )
            .idempotency_key(format!("domains.recheck:{}", now.unix_timestamp() / 86_400))
            .max_attempts(3);
            if let Err(e) = queue.enqueue(domains).await {
                tracing::warn!(error = %e, "could not schedule the domain check");
            }
        }
        // The models of the services, read again once a day: some end (ADR-0168).
        let models = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_agent::model_ends::REFRESH_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("models.refresh:{}", now.unix_timestamp() / 86_400))
        .max_attempts(1);
        if let Err(e) = queue.enqueue(models).await {
            tracing::warn!(error = %e, "could not schedule the reading of the lists of models");
        }
        // Birthday reminders, every quarter of an hour (idempotent per person and year).
        let birthdays = NewJob::new(DEFAULT_QUEUE, notify_jobs::BIRTHDAYS_KIND, serde_json::json!({}))
            .idempotency_key(format!("people.birthdays:{}", now.unix_timestamp() / 900))
            .max_attempts(3);
        if let Err(e) = queue.enqueue(birthdays).await {
            tracing::warn!(error = %e, "could not schedule birthday reminders");
        }
        // Who takes turns on a page, and whose turn began: each person once for each turn.
        let turns = NewJob::new(
            DEFAULT_QUEUE,
            bragnan_pages::people::JOB_KIND,
            serde_json::json!({}),
        )
        .idempotency_key(format!("pages.turns:{}", now.unix_timestamp() / 900))
        .max_attempts(3);
        if let Err(e) = queue.enqueue(turns).await {
            tracing::warn!(error = %e, "could not schedule the turns of the pages");
        }
    }
}
