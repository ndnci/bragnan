//! `bragnan-worker`: runs durable jobs and periodic schedules until SIGINT/SIGTERM.

use anyhow::Context;
use bragnan_core::config::Config;
use bragnan_db::Db;
use bragnan_queue::{Lane, Queue, Worker, WorkerConfig};
use bragnan_worker::{
    DEFAULT_QUEUE, MAINTENANCE_QUEUE, maintenance, memory_jobs, run_maintenance_schedule, sound,
};
use tokio_util::sync::CancellationToken;

fn main() -> anyhow::Result<std::process::ExitCode> {
    // Isolated document extraction (see memory_jobs): no configuration, no runtime, no database.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("extract") {
        return Ok(bragnan_worker::memory_jobs::extract_main(
            args.get(2).map(String::as_str).unwrap_or(""),
        ));
    }
    if args.get(1).map(String::as_str) == Some("pages") {
        return Ok(bragnan_worker::memory_jobs::pages_main(
            args.get(2).map(String::as_str).unwrap_or(""),
            args.get(3).map(String::as_str).unwrap_or(""),
        ));
    }
    if args.get(1).map(String::as_str) == Some("sound") {
        return Ok(sound::sound_main(&args[2..]));
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(serve())?;
    Ok(std::process::ExitCode::SUCCESS)
}

async fn serve() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let cfg = Config::from_env().context("invalid configuration")?;
    let _log_guard = bragnan_core::telemetry::init_for(&cfg, "bragnan-worker");
    let db = Db::connect_patiently(
        cfg.database_url.expose(),
        cfg.db_max_connections.max(DB_CONNECTIONS),
        bragnan_db::STARTUP_PATIENCE,
    )
    .await
    .context("database connection failed")?;
    db.migrate().await.context("database migration failed")?;
    // The update or the restart is over: this worker takes work again (ADR-0121).
    sqlx::query("DELETE FROM maintenance")
        .execute(db.system())
        .await
        .context("the end of the maintenance could not be recorded")?;
    // The vault keyring is required: refuse to start rather than run without encryption keys.
    let keyring =
        bragnan_vault::Keyring::load(&cfg.master_key_file).map_err(|e| anyhow::anyhow!(e.message))?;
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(keyring));
    // With the settings an administrator saved in the app (ADR-0083).
    let environment = bragnan_settings::Environment::default();
    let saved = bragnan_settings::version(db.system())
        .await
        .map_err(|e| anyhow::anyhow!(e.message))?;
    let cfg = environment
        .load(db.system(), &envelope)
        .await
        .map_err(|e| anyhow::anyhow!(e.message))
        .context("the saved settings could not be read")?;
    bragnan_vault::issuers::start(&cfg.public_url, cfg.card_issuers_url.as_deref());
    // The model provider the host supplies, if any (ADR-0050); the API does the same at its start.
    match bragnan_agent::providers::ensure_managed(&db, &envelope, cfg.mode, cfg.managed_provider.as_ref())
        .await
    {
        Ok(outcome) => tracing::info!(?outcome, "managed model provider"),
        Err(e) => tracing::error!(error = %e.message, "the managed model provider could not be set up"),
    }
    // Another domain may have become the main one, which restarts this (ADR-0265); the daily check does it again.
    if let Err(e) = bragnan_github::app::keep_hook(
        db.system(),
        &envelope,
        &bragnan_github::Settings::from_config(&cfg),
    )
    .await
    {
        tracing::warn!(error = %e.message, "GitHub could not be given the address of this instance");
    }
    let queue = Queue::new(db.clone());
    let embedders = bragnan_agent::memory::Embedders::from_config(&cfg, envelope.clone());
    if let Err(e) = bragnan_agent::embedding_models::clean(queue.db(), embedders.store()).await {
        tracing::warn!(error = %e.message, "unfinished model installations were not cleaned up");
    }
    let app_runtime = std::sync::Arc::new(
        bragnan_apps::runtime::Runtime::new()
            .context("cannot start the app sandbox")?
            .with_apps_dir(cfg.apps.data_dir.clone()),
    );
    // Script runtimes compiled now, not on an app's first call (ADR-0049).
    app_runtime.keep_warm();

    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into());
    let process = Process {
        worker_id: format!("{host}-{}", std::process::id()),
        stores: bragnan_files::Stores::new(envelope.clone(), cfg.storage_dir.clone()),
        lanes: lanes(),
        queue: queue.clone(),
        envelope: envelope.clone(),
        embedders: embedders.clone(),
        app_runtime,
    };

    let shutdown = CancellationToken::new();
    let questions = tokio::spawn(bragnan_agent::query_vectors::serve(
        db.clone(),
        embedders,
        shutdown.clone(),
    ));
    let local_models = tokio::spawn(bragnan_agent::local_models::follow(
        db.clone(),
        bragnan_agent::local_models::LocalModels::from_config(&cfg, envelope.clone()),
        shutdown.clone(),
    ));
    // The science kits administrators installed (ADR-0100).
    let kits = tokio::spawn(bragnan_agent::kits::follow(
        db.clone(),
        bragnan_sandbox::client::SandboxClient::from_config(&cfg),
        shutdown.clone(),
    ));
    // The state of the server: when it suffers, Bragnan's optional work waits first (ADR-0127).
    let host = tokio::spawn(bragnan_worker::host::watch(
        db.clone(),
        process.worker_id.clone(),
        bragnan_sandbox::client::SandboxClient::from_config(&cfg),
        shutdown.clone(),
    ));
    let schedule = tokio::spawn(run_maintenance_schedule(queue, shutdown.clone()));
    // Outside the queue: it settles what the queue lost, even when every place is taken.
    let settling = tokio::spawn(bragnan_agent::runs::settle_lost_often(
        db.clone(),
        shutdown.clone(),
    ));
    let signal = {
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            wait_for_signal().await;
            shutdown.cancel();
        })
    };
    let changed = std::sync::Arc::new(tokio::sync::Notify::new());
    let watching = tokio::spawn(bragnan_settings::watch(
        db.system().clone(),
        saved,
        shutdown.clone(),
        {
            let changed = changed.clone();
            move || {
                changed.notify_one();
                std::future::ready(())
            }
        },
    ));

    // What runs with the settings of the moment. When they change, another one takes the next jobs
    // while the jobs already running finish with the settings they started with.
    let mut workers = tokio::task::JoinSet::new();
    let mut current = process.with(&cfg)?;
    loop {
        let replaced = CancellationToken::new();
        let chats_stop = shutdown.child_token();
        let chats = tokio::spawn(bragnan_worker::chat_jobs::run(
            db.clone(),
            current.chats,
            cfg.public_url.clone(),
            chats_stop.clone(),
        ));
        let limits = tokio::spawn(bragnan_worker::sandbox_jobs::follow_limits(
            db.clone(),
            current.sandbox,
            chats_stop.clone(),
        ));
        // Not waited for when the settings change: a tool that is slow to answer holds up nothing, and one worker
        // sends at a time whatever happens.
        tokio::spawn(bragnan_worker::traces::run(
            db.clone(),
            current.traces,
            chats_stop.clone(),
        ));
        workers.spawn(
            current
                .worker
                .run_until_replaced(shutdown.clone(), replaced.clone()),
        );
        let next = next_settings(&process, &environment, &db, &changed, &shutdown).await;
        // One loop at a time talks to the chat apps: Telegram refuses two pollers.
        chats_stop.cancel();
        let _ = chats.await;
        let _ = limits.await;
        replaced.cancel();
        while workers.try_join_next().is_some() {}
        match next {
            Some(n) => current = n,
            None => break,
        }
    }
    while workers.join_next().await.is_some() {}
    let _ = schedule.await;
    let _ = settling.await;
    let _ = questions.await;
    let _ = watching.await;
    let _ = local_models.await;
    let _ = kits.await;
    let _ = host.await;
    signal.abort();
    Ok(())
}

/// Waits for settings that changed and can be used; `None` when the worker stops.
async fn next_settings(
    process: &Process,
    environment: &bragnan_settings::Environment,
    db: &Db,
    changed: &tokio::sync::Notify,
    shutdown: &CancellationToken,
) -> Option<Configured> {
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return None,
            _ = changed.notified() => {}
        }
        let made = match environment.load(db.system(), &process.envelope).await {
            Ok(cfg) => process.with(&cfg).map_err(|e| format!("{e:#}")),
            Err(e) => Err(e.message),
        };
        match made {
            Ok(next) => {
                tracing::info!("settings read again");
                return Some(next);
            }
            Err(e) => tracing::error!(error = %e, "the new settings could not be taken up"),
        }
    }
}

/// Everything else at the same time.
const OTHER_PLACES: usize = 4;
/// Each request asks the database for a connection now and then, so the worker keeps enough.
const DB_CONNECTIONS: u32 = 20;

fn lanes() -> Vec<Lane> {
    vec![
        Lane::new(vec![bragnan_agent::RUN_QUEUE.into()], bragnan_agent::RUN_PLACES)
            .per_person(bragnan_agent::RUN_PLACES_PER_PERSON),
        Lane::new(
            vec![
                DEFAULT_QUEUE.into(),
                MAINTENANCE_QUEUE.into(),
                bragnan_agent::memory::MEMORY_QUEUE.into(),
            ],
            OTHER_PLACES,
        ),
    ]
}

/// What stays for as long as the process runs.
struct Process {
    worker_id: String,
    queue: Queue,
    envelope: bragnan_vault::Envelope,
    stores: std::sync::Arc<bragnan_files::Stores>,
    embedders: bragnan_agent::memory::Embedders,
    app_runtime: std::sync::Arc<bragnan_apps::runtime::Runtime>,
    lanes: Vec<Lane>,
}

/// What is made from the configuration.
struct Configured {
    worker: Worker,
    chats: bragnan_channels::Clients,
    sandbox: Option<bragnan_sandbox::client::SandboxClient>,
    traces: Option<bragnan_core::config::TracesConfig>,
}

impl Process {
    fn with(&self, cfg: &Config) -> anyhow::Result<Configured> {
        let Process {
            envelope,
            stores,
            embedders,
            app_runtime,
            ..
        } = self;
        bragnan_vault::sources::allow_private_origins(cfg.vault_import_private.clone());
        let outgoing =
            bragnan_notify::outgoing::Outgoing::from_config(cfg).map_err(|e| anyhow::anyhow!(e.message))?;
        let invitations = bragnan_agent::tools::spaces::Mail {
            outgoing: outgoing.clone(),
            public_url: cfg.public_url.clone(),
            found: cfg.people_found,
        };
        let chats = bragnan_channels::Clients::from_config(cfg)
            .map_err(|e| anyhow::anyhow!(e.message))?
            .with_db(self.queue.db().clone());
        let channels = std::sync::Arc::new(
            bragnan_notify::deliver::Channels::new(
                None,
                envelope.clone(),
                cfg.public_url.clone(),
                cfg.push_contact.clone(),
            )
            .with_outgoing(outgoing)
            .with_chats(chats.clone())
            .with_mobile(cfg.mobile_push.as_ref().map(|m| bragnan_notify::expo::ExpoPush {
                url: m.url.clone(),
                access_token: m.access_token.clone(),
                // Configuration allows plain HTTP for loopback test servers only, outside production.
                policy: if m.url.starts_with("http://") {
                    bragnan_net::Policy::AllowPrivate
                } else {
                    bragnan_net::Policy::PublicOnly
                },
            })),
        );
        let drives = bragnan_drives::Service::from_config(cfg, envelope.clone());
        // Documents and web pages are read by the extractor in a process of its own (ADR-0099).
        let documents = bragnan_agent::tools::documents::Documents::new(
            std::sync::Arc::new(|kind, bytes| {
                Box::pin(async move { memory_jobs::extract_isolated(kind, &bytes).await })
            }),
            memory_jobs::eyes(cfg),
            sound::ears(cfg),
        );
        let oauth = bragnan_oauth::Clients::from_config(cfg);
        // Models that answer through a sign-in (a ChatGPT plan) renew their tokens with these rules.
        bragnan_agent::providers::set_sign_in_clients(oauth.clone());
        bragnan_ways_out::set_tunnels(bragnan_ways_out::Tunnels::from_config(cfg));
        let calendar_settings = bragnan_calendar::Settings::from_config(cfg);
        let mail_settings = bragnan_mail::Settings {
            private_hosts: cfg.mail_private_hosts.clone(),
            oauth: oauth.clone(),
            out: None,
        };
        // App writing (ADR-0032): JavaScript apps always (ADR-0046); Rust apps when the sandbox can
        // build them and the instance allows it (ADR-0045).
        let app_authoring = Some(bragnan_agent::tools::app_drafts::AppAuthoring {
            builder: bragnan_agent::app_build::Builder {
                sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
                runtime: app_runtime.clone(),
            },
            data_dir: cfg.apps.data_dir.clone(),
            catalog: cfg.apps.catalog.clone(),
            production: cfg.mode == bragnan_core::config::Mode::Production,
        });
        let backups = bragnan_backups::Backups {
            db: self.queue.db().clone(),
            stores: stores.clone(),
            env: envelope.clone(),
        };
        // What is learned from requests (ADR-0095).
        let learner = bragnan_agent::learning::Learner {
            envelope: envelope.clone(),
            mode: cfg.mode,
            embedders: embedders.clone(),
            reliability: bragnan_agent::reliability::Reliability::from_config(cfg),
            learning: cfg.learning,
        };
        let nights = bragnan_agent::memory_night::Allowed::new(&cfg.features, cfg.memory_daily);
        let training = bragnan_worker::training_jobs::Training {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
            stores: stores.clone(),
            limits: bragnan_files::Limits {
                default_quota: cfg.files.default_quota_bytes,
                scanning: cfg.files.clamav_addr.is_some(),
            },
            initial: bragnan_agent::sandbox_features::Features::from_config(cfg),
        };
        // What the assistant can do, and the programs of automations of what they declare (ADR-0290).
        let tools = bragnan_agent::tools::Registry::builtin()
            .with_invitations(invitations)
            .with_files(stores.clone(), Some(documents.clone()))
            .with_file_writing(
                stores.clone(),
                bragnan_files::Limits {
                    default_quota: cfg.files.default_quota_bytes,
                    scanning: cfg.files.clamav_addr.is_some(),
                },
            )
            .with_tunnels(bragnan_ways_out::Tunnels::from_config(cfg))
            .with_web(&cfg.research_sources, documents.clone())
            .with_teaching(&cfg.teaching)
            .with_media(bragnan_agent::tools::media::MediaAccess::from_config(
                cfg,
                stores.clone(),
            ))
            .with_drives(drives.clone(), stores.clone())
            .with_computers(&bragnan_agent::tools::computer::ComputerAccess {
                stores: stores.clone(),
                limits: bragnan_files::Limits {
                    default_quota: cfg.files.default_quota_bytes,
                    scanning: cfg.files.clamav_addr.is_some(),
                },
            })
            .with_phone(bragnan_agent::calls::Twilio::from_config(
                cfg.sms.as_ref(),
                &cfg.public_url,
            ))
            .with_calls(bragnan_worker::sound::of_calls(cfg))
            .with_old_server(&bragnan_agent::imports::remote::Access::from_config(
                cfg,
                envelope.clone(),
                stores.clone(),
            ))
            .with_mail(mail_settings.clone())
            .with_calendar(calendar_settings.clone())
            .with_apis(std::sync::Arc::new(cfg.api_private.clone()))
            .with_service_events(bragnan_agent::tools::mcp::McpAccess {
                private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                oauth: oauth.clone(),
                ..Default::default()
            })
            .with_mcp_servers(bragnan_agent::tools::mcp::McpAccess {
                private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                oauth: oauth.clone(),
                agents: cfg.features.has(bragnan_mcp::a2a::FEATURE),
                ..Default::default()
            })
            .with_github(bragnan_github::Settings::from_config(cfg))
            .with_addresses(bragnan_addresses::Addresses::from_config(cfg))
            .with_sandbox(bragnan_sandbox::client::SandboxClient::from_config(cfg))
            .with_browser(bragnan_agent::tools::browser::BrowserAccess::from_config(
                cfg,
                stores.clone(),
            ))
            .with_workshop(bragnan_agent::tools::workshop::WorkshopAccess::from_config(
                cfg,
                stores.clone(),
            ))
            .with_app_authoring(app_authoring)
            .with_learning(cfg.learning)
            .with_filing(cfg.topics)
            .with_instance_settings(bragnan_settings::Environment::default())
            .with_feature_requests()
            .with_setup(bragnan_agent::feature_requests::Setup::new(cfg, &chats))
            .with_own_checks(app_runtime.clone());
        let automations = bragnan_worker::automation_jobs::Tick {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
            initial: bragnan_agent::sandbox_features::Features::from_config(cfg),
            envelope: envelope.clone(),
            tunnels: bragnan_ways_out::Tunnels::from_config(cfg),
            briefs: cfg.features.has(bragnan_automations::brief::FEATURE),
            kept_texts: cfg.features.has(bragnan_automations::kept::FEATURE),
            spaces: cfg.features.has(bragnan_agent::threads::FEATURE),
            tools: tools.clone(),
            embedders: embedders.clone(),
        };
        let worker = Worker::new(
            self.queue.clone(),
            WorkerConfig {
                machine: bragnan_agent::embedding_models::machine_report(embedders.store()),
                ..WorkerConfig::new(self.worker_id.clone(), Vec::new())
            },
        )
        .with_lanes(self.lanes.clone())
        .register(maintenance::PrivateRequests {
            hours: cfg.private_hours,
        })
        .register(maintenance::Purge {
            usage_detail_days: cfg.usage_detail_days,
        })
        .register(bragnan_worker::task_jobs::Reminders)
        .register(bragnan_worker::chat_jobs::Receive(
            bragnan_agent::chat_files::Receiver {
                db: self.queue.db().clone(),
                clients: chats.clone(),
                stores: stores.clone(),
                limits: bragnan_files::Limits {
                    default_quota: cfg.files.default_quota_bytes,
                    scanning: cfg.files.clamav_addr.is_some(),
                },
                envelope: envelope.clone(),
                voice: bragnan_agent::voice::Means::from_config(cfg),
            },
        ))
        .register(bragnan_worker::sandbox_jobs::BuildImage {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
            initial: bragnan_agent::sandbox_features::Features::from_config(cfg),
            setup: bragnan_agent::feature_requests::Setup::new(cfg, &chats),
        })
        .register(bragnan_worker::workshop_jobs::WorkOn {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
        })
        .register(bragnan_worker::call_jobs::Step::from_config(
            cfg,
            envelope.clone(),
            stores.clone(),
        ))
        .register(bragnan_worker::training_jobs::Step(training.clone()))
        .register(bragnan_worker::training_jobs::Predict(training.clone()))
        .register(bragnan_worker::training_jobs::Robot(training))
        .register(bragnan_worker::workshop_jobs::Removals {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
        })
        .register(bragnan_worker::app_jobs::PythonRuntime {
            apps_dir: cfg.apps.data_dir.clone(),
            production: cfg.mode == bragnan_core::config::Mode::Production,
        })
        .register(bragnan_worker::app_jobs::Publications::from_config(cfg, envelope))
        .register(bragnan_worker::app_jobs::NewVersions::from_config(cfg))
        .register(bragnan_worker::updates::Check::from_config(cfg))
        .register(bragnan_worker::server_jobs::NightlyBackup::from_config(cfg))
        .register(bragnan_worker::auto_updates::Auto::from_config(cfg, envelope))
        .register(bragnan_worker::install_count::Count::from_config(cfg))
        .register(bragnan_worker::disk_jobs::ReadDisk::from_config(cfg))
        .register(bragnan_worker::server_jobs::DomainsRecheck::from_config(
            cfg,
            envelope.clone(),
        ))
        .register(bragnan_worker::notify_jobs::Deliver { channels })
        .register(bragnan_worker::notify_jobs::Birthdays)
        .register(bragnan_worker::notify_jobs::Turns)
        .register(bragnan_worker::task_jobs::Alone {
            on: cfg.features.has(bragnan_tasks::alone::FEATURE),
        })
        .register(bragnan_agent::security_check::Week {
            on: cfg.features.has(bragnan_agent::security_check::FEATURE),
            config: std::sync::Arc::new(cfg.clone()),
        })
        .register(bragnan_worker::model_jobs::Refresh {
            envelope: envelope.clone(),
            mode: cfg.mode,
        })
        .register(bragnan_worker::automation_jobs::Program(automations.clone()))
        .register(automations)
        .register(bragnan_worker::service_jobs::Events::from_config(
            cfg, envelope, &oauth,
        ))
        .register(bragnan_worker::mail_jobs::Commands {
            envelope: envelope.clone(),
            settings: mail_settings.clone(),
        })
        .register(bragnan_worker::calendar_jobs::Sync {
            envelope: envelope.clone(),
            settings: calendar_settings.clone(),
        })
        .register(bragnan_worker::bank_jobs::Sync {
            on: cfg.features.has(bragnan_bank::FEATURE),
            envelope: envelope.clone(),
            settings: bragnan_bank::Settings::from_config(cfg),
        })
        .register(bragnan_worker::contact_jobs::Sync {
            on: cfg.features.has(bragnan_calendar::contacts::FEATURE),
            envelope: envelope.clone(),
            settings: calendar_settings.clone(),
        })
        .register(bragnan_worker::github_jobs::PushDrafts {
            envelope: envelope.clone(),
            settings: bragnan_github::Settings::from_config(cfg),
        })
        .register(bragnan_worker::file_jobs::Scan {
            stores: stores.clone(),
            clamd: cfg.files.clamav_addr.clone(),
        })
        .register(bragnan_worker::file_jobs::Links {
            stores: stores.clone(),
            on: cfg.features.has(bragnan_files::notes::FEATURE),
        })
        .register(bragnan_worker::file_jobs::Dates {
            stores: stores.clone(),
        })
        .register(bragnan_worker::file_jobs::Migrate {
            stores: stores.clone(),
        })
        .register(bragnan_worker::table_jobs::Import)
        .register(bragnan_worker::copy_jobs::Copies(
            bragnan_agent::copying::run::Copier {
                envelope: envelope.clone(),
                private: std::sync::Arc::new(cfg.api_private.clone()),
                tunnels: bragnan_ways_out::Tunnels::from_config(cfg),
            },
        ))
        .register(bragnan_worker::file_jobs::Purge {
            stores: stores.clone(),
            trash_days: cfg.files.trash_days,
        })
        .register(bragnan_worker::vault_jobs::SyncSources {
            envelope: envelope.clone(),
        })
        .register(bragnan_worker::vault_jobs::CloseCards {
            envelope: envelope.clone(),
        })
        .register(bragnan_vault::rewrap::Rewrap {
            envelope: envelope.clone(),
        })
        .register(memory_jobs::Ingest {
            envelope: envelope.clone(),
            eyes: memory_jobs::eyes(cfg),
        })
        .register(memory_jobs::Embed {
            embedders: embedders.clone(),
        })
        .register(memory_jobs::Folders {
            on: cfg.features.has(bragnan_agent::kept_folders::FEATURE),
            drives: drives.clone(),
        })
        .register(memory_jobs::Sweep {
            embedders: embedders.clone(),
        })
        .register(bragnan_agent::embedding_models::Install {
            embedders: embedders.clone(),
        })
        // What was imported from another assistant (ADR-0135), step by step, then its reading (ADR-0056), one
        // segment per job.
        .register(bragnan_agent::imports::job::Runner(
            bragnan_agent::imports::Imports {
                db: self.queue.db().clone(),
                stores: stores.clone(),
                env: envelope.clone(),
                mode: cfg.mode,
                limits: bragnan_files::Limits {
                    default_quota: cfg.files.default_quota_bytes,
                    scanning: cfg.files.clamav_addr.is_some(),
                },
            },
        ))
        .register(bragnan_agent::imports::undo::Undoer(
            bragnan_agent::imports::Imports {
                db: self.queue.db().clone(),
                stores: stores.clone(),
                env: envelope.clone(),
                mode: cfg.mode,
                limits: bragnan_files::Limits {
                    default_quota: cfg.files.default_quota_bytes,
                    scanning: cfg.files.clamav_addr.is_some(),
                },
            },
        ))
        // The members' own backups (ADR-0136).
        .register(bragnan_backups::Maker(backups.clone()))
        .register(bragnan_backups::Restorer(backups.clone()))
        .register(bragnan_agent::imports::digest::Digester {
            envelope: envelope.clone(),
            mode: cfg.mode,
            embedders: embedders.clone(),
            reliability: bragnan_agent::reliability::Reliability::from_config(cfg),
        })
        .register(bragnan_agent::learning::Reflect(learner.clone()))
        .register(bragnan_agent::learning::Review)
        .register(bragnan_agent::habits::CompareDraft {
            settings: mail_settings.clone(),
            envelope: envelope.clone(),
        })
        .register(bragnan_agent::teaching::writing::Write(
            bragnan_agent::teaching::writing::Teacher {
                envelope: envelope.clone(),
                mode: cfg.mode,
                embedders: embedders.clone(),
                reliability: bragnan_agent::reliability::Reliability::from_config(cfg),
            },
        ))
        .register(bragnan_agent::teaching::training::Follow(
            bragnan_agent::teaching::training::Follower {
                config: cfg.teaching.clone(),
            },
        ))
        .register(bragnan_agent::memory_night::Nights(nights))
        .register(bragnan_agent::memory_night::One {
            allowed: nights,
            learner: learner.clone(),
        })
        .register(bragnan_agent::memory_tidy::One {
            on: cfg.features.has(bragnan_agent::memory_tidy::FEATURE),
            learner: learner.clone(),
        })
        .register(bragnan_agent::automation_care::Find {
            on: cfg.features.has(bragnan_agent::automation_care::FEATURE),
        })
        .register(bragnan_agent::automation_care::One {
            on: cfg.features.has(bragnan_agent::automation_care::FEATURE),
            learner: learner.clone(),
        })
        .register(bragnan_agent::goals::Tick {
            on: cfg.features.has(bragnan_agent::goals::FEATURE),
        })
        .register(bragnan_agent::goals::Check {
            on: cfg.features.has(bragnan_agent::goals::FEATURE),
            learner: learner.clone(),
        })
        .register(bragnan_agent::learning::ReviewOne(learner))
        // The security review of an app draft before it is published (ADR-0115).
        .register(bragnan_agent::app_review::ReviewDraft(
            bragnan_agent::app_review::Reviewer {
                envelope: envelope.clone(),
                mode: cfg.mode,
                embedders: embedders.clone(),
                reliability: bragnan_agent::reliability::Reliability::from_config(cfg),
            },
        ))
        .register(bragnan_agent::executor::RunExecutor {
            reliability: bragnan_agent::reliability::Reliability::from_config(cfg),
            envelope: envelope.clone(),
            mode: cfg.mode,
            tools,
            embedders: embedders.clone(),
            files: Some(stores.clone()),
            apps: Some(std::sync::Arc::new(bragnan_agent::tools::apps::AppHost {
                runtime: app_runtime.clone(),
                data_dir: cfg.apps.data_dir.clone(),
            })),
            mcp: Some(bragnan_agent::tools::mcp::McpAccess {
                private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                oauth: oauth.clone(),
                sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
                no_screens: !cfg.features.has(bragnan_mcp::screens::FEATURE),
                agents: cfg.features.has(bragnan_mcp::a2a::FEATURE),
            }),
        })
        .register(bragnan_agent::approvals::ExpireApprovals)
        .register(bragnan_agent::voice_local::Install {
            voice: bragnan_agent::voice_local::LocalVoice::from_config(cfg),
        });
        Ok(Configured {
            worker,
            chats,
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(cfg),
            traces: cfg.traces.clone(),
        })
    }
}

async fn wait_for_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
