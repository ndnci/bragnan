//! `bragnan-worker`: runs durable jobs and periodic schedules until SIGINT/SIGTERM.

use anyhow::Context;
use bragnan_core::config::Config;
use bragnan_db::Db;
use bragnan_queue::{Queue, Worker, WorkerConfig};
use bragnan_worker::{DEFAULT_QUEUE, MAINTENANCE_QUEUE, maintenance, memory_jobs, run_maintenance_schedule};
use tokio_util::sync::CancellationToken;

fn main() -> anyhow::Result<std::process::ExitCode> {
    // Isolated document extraction (see memory_jobs): no configuration, no runtime, no database.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("extract") {
        return Ok(bragnan_worker::memory_jobs::extract_main(
            args.get(2).map(String::as_str).unwrap_or(""),
        ));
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
        cfg.db_max_connections,
        bragnan_db::STARTUP_PATIENCE,
    )
    .await
    .context("database connection failed")?;
    db.migrate().await.context("database migration failed")?;
    // The vault keyring is required: refuse to start rather than run without encryption keys.
    let keyring =
        bragnan_vault::Keyring::load(&cfg.master_key_file).map_err(|e| anyhow::anyhow!(e.message))?;
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(keyring));
    bragnan_vault::sources::allow_private_origins(cfg.vault_import_private.clone());
    bragnan_vault::issuers::start(&cfg.public_url, cfg.card_issuers_url.as_deref());
    // The model provider the host supplies, if any (ADR-0050); the API does the same at its start.
    match bragnan_agent::providers::ensure_managed(&db, &envelope, cfg.mode, cfg.managed_provider.as_ref())
        .await
    {
        Ok(outcome) => tracing::info!(?outcome, "managed model provider"),
        Err(e) => tracing::error!(error = %e.message, "the managed model provider could not be set up"),
    }
    let outgoing =
        bragnan_notify::outgoing::Outgoing::from_config(&cfg).map_err(|e| anyhow::anyhow!(e.message))?;
    let chats = bragnan_channels::Clients::from_config(cfg.telegram.as_ref(), cfg.whatsapp.as_ref())
        .map_err(|e| anyhow::anyhow!(e.message))?;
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
    let stores = bragnan_files::Stores::new(envelope.clone(), cfg.storage_dir.clone());
    let drives = bragnan_drives::Service::from_config(&cfg, envelope.clone());
    let oauth = bragnan_oauth::Clients::from_config(&cfg);
    // Models that answer through a sign-in (a ChatGPT plan) renew their tokens with these rules.
    bragnan_agent::providers::set_sign_in_clients(oauth.clone());
    let calendar_settings = bragnan_calendar::Settings::from_config(&cfg);
    let mail_settings = bragnan_mail::Settings {
        private_hosts: cfg.mail_private_hosts.clone(),
        oauth: oauth.clone(),
    };
    let chat_db = db.clone();
    let queue = Queue::new(db);
    let embedders = bragnan_agent::memory::Embedders::from_config(&cfg, envelope.clone());
    if let Err(e) = bragnan_agent::embedding_models::clean(queue.db(), embedders.store()).await {
        tracing::warn!(error = %e.message, "unfinished model installations were not cleaned up");
    }

    let question_embedders = embedders.clone();

    let app_runtime = std::sync::Arc::new(
        bragnan_apps::runtime::Runtime::new()
            .context("cannot start the app sandbox")?
            .with_apps_dir(cfg.apps.data_dir.clone()),
    );
    // Script runtimes compiled now, not on an app's first call (ADR-0049).
    app_runtime.keep_warm();

    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into());
    let worker_id = format!("{host}-{}", std::process::id());
    // App writing (ADR-0032): JavaScript apps always (ADR-0046); Rust apps when the sandbox can
    // build them and the instance allows it (ADR-0045).
    let app_authoring = Some(bragnan_agent::tools::app_drafts::AppAuthoring {
        builder: bragnan_agent::app_build::Builder {
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
            runtime: app_runtime.clone(),
        },
        data_dir: cfg.apps.data_dir.clone(),
        catalog: cfg.apps.catalog.clone(),
        production: cfg.mode == bragnan_core::config::Mode::Production,
    });
    let worker = Worker::new(
        queue.clone(),
        WorkerConfig {
            machine: bragnan_agent::embedding_models::machine_report(embedders.store()),
            ..WorkerConfig::new(
                worker_id,
                vec![
                    bragnan_agent::RUN_QUEUE.into(),
                    DEFAULT_QUEUE.into(),
                    MAINTENANCE_QUEUE.into(),
                    bragnan_agent::memory::MEMORY_QUEUE.into(),
                ],
            )
        },
    )
    .register(maintenance::Purge {
        usage_detail_days: cfg.usage_detail_days,
    })
    .register(bragnan_worker::task_jobs::Reminders)
    .register(bragnan_worker::sandbox_jobs::BuildImage {
        sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
        initial: bragnan_agent::sandbox_features::Features::from_config(&cfg),
    })
    .register(bragnan_worker::app_jobs::PythonRuntime {
        apps_dir: cfg.apps.data_dir.clone(),
        production: cfg.mode == bragnan_core::config::Mode::Production,
    })
    .register(bragnan_worker::updates::Check::from_config(&cfg))
    .register(bragnan_worker::server_jobs::NightlyBackup::from_config(&cfg))
    .register(bragnan_worker::server_jobs::DomainsRecheck::from_config(&cfg))
    .register(bragnan_worker::notify_jobs::Deliver { channels })
    .register(bragnan_worker::notify_jobs::Birthdays)
    .register(bragnan_worker::automation_jobs::Tick {
        sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
        initial: bragnan_agent::sandbox_features::Features::from_config(&cfg),
    })
    .register(bragnan_worker::mail_jobs::Commands {
        envelope: envelope.clone(),
        settings: mail_settings.clone(),
    })
    .register(bragnan_worker::calendar_jobs::Sync {
        envelope: envelope.clone(),
        settings: calendar_settings.clone(),
    })
    .register(bragnan_worker::github_jobs::PushDrafts {
        envelope: envelope.clone(),
        settings: bragnan_github::Settings::from_config(&cfg),
    })
    .register(bragnan_worker::file_jobs::Scan {
        stores: stores.clone(),
        clamd: cfg.files.clamav_addr.clone(),
    })
    .register(bragnan_worker::file_jobs::Migrate {
        stores: stores.clone(),
    })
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
    .register(memory_jobs::Ingest)
    .register(memory_jobs::Embed {
        embedders: embedders.clone(),
    })
    .register(memory_jobs::Sweep {
        embedders: embedders.clone(),
    })
    .register(bragnan_agent::embedding_models::Install {
        embedders: embedders.clone(),
    })
    // Reading what was imported (ADR-0056), one segment per job.
    .register(bragnan_agent::imports::digest::Digester {
        envelope: envelope.clone(),
        mode: cfg.mode,
        embedders: embedders.clone(),
    })
    .register(bragnan_agent::executor::RunExecutor {
        envelope,
        mode: cfg.mode,
        tools: bragnan_agent::tools::Registry::builtin()
            .with_files(stores.clone())
            .with_drives(drives, stores.clone())
            .with_mail(mail_settings.clone())
            .with_calendar(calendar_settings.clone())
            .with_github(bragnan_github::Settings::from_config(&cfg))
            .with_addresses(bragnan_addresses::Addresses::from_config(&cfg))
            .with_sandbox(bragnan_sandbox::client::SandboxClient::from_config(&cfg))
            .with_browser(bragnan_agent::tools::browser::BrowserAccess::from_config(
                &cfg,
                stores.clone(),
            ))
            .with_app_authoring(app_authoring),
        embedders,
        files: Some(stores.clone()),
        apps: Some(std::sync::Arc::new(bragnan_agent::tools::apps::AppHost {
            runtime: app_runtime.clone(),
            data_dir: cfg.apps.data_dir.clone(),
        })),
        mcp: Some(bragnan_agent::tools::mcp::McpAccess {
            private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
            oauth: oauth.clone(),
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
        }),
    })
    .register(bragnan_agent::approvals::ExpireApprovals)
    .register(bragnan_agent::voice_local::Install {
        voice: bragnan_agent::voice_local::LocalVoice::from_config(&cfg),
    });

    let shutdown = CancellationToken::new();
    let questions = tokio::spawn(bragnan_agent::query_vectors::serve(
        chat_db.clone(),
        question_embedders,
        shutdown.clone(),
    ));
    let schedule = tokio::spawn(run_maintenance_schedule(queue, shutdown.clone()));
    let chat_loop = tokio::spawn(bragnan_worker::chat_jobs::run(
        chat_db,
        chats,
        cfg.public_url.clone(),
        shutdown.clone(),
    ));
    let signal = {
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            wait_for_signal().await;
            shutdown.cancel();
        })
    };
    worker.run(shutdown.clone()).await;
    shutdown.cancel();
    let _ = schedule.await;
    let _ = chat_loop.await;
    let _ = questions.await;
    signal.abort();
    Ok(())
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
