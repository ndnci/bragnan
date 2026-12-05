//! `bragnan-worker`: runs durable jobs and periodic schedules until SIGINT/SIGTERM.

use anyhow::Context;
use bragnan_core::config::Config;
use bragnan_db::Db;
use bragnan_queue::{Queue, Worker, WorkerConfig};
use bragnan_worker::{DEFAULT_QUEUE, MAINTENANCE_QUEUE, maintenance, run_maintenance_schedule};
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let cfg = Config::from_env().context("invalid configuration")?;
    bragnan_core::telemetry::init(cfg.log_format);
    let db = Db::connect(cfg.database_url.expose(), cfg.db_max_connections)
        .await
        .context("database connection failed")?;
    db.migrate().await.context("database migration failed")?;
    // The vault keyring is required: refuse to start rather than run without encryption keys.
    let keyring =
        bragnan_vault::Keyring::load(&cfg.master_key_file).map_err(|e| anyhow::anyhow!(e.message))?;
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(keyring));
    let queue = Queue::new(db);

    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into());
    let worker_id = format!("{host}-{}", std::process::id());
    let worker = Worker::new(
        queue.clone(),
        WorkerConfig::new(
            worker_id,
            vec![
                bragnan_agent::RUN_QUEUE.into(),
                DEFAULT_QUEUE.into(),
                MAINTENANCE_QUEUE.into(),
            ],
        ),
    )
    .register(maintenance::Purge)
    .register(bragnan_vault::rewrap::Rewrap {
        envelope: envelope.clone(),
    })
    .register(bragnan_agent::executor::RunExecutor {
        envelope,
        mode: cfg.mode,
        tools: bragnan_agent::tools::Registry::builtin(),
    })
    .register(bragnan_agent::approvals::ExpireApprovals);

    let shutdown = CancellationToken::new();
    let schedule = tokio::spawn(run_maintenance_schedule(queue, shutdown.clone()));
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
