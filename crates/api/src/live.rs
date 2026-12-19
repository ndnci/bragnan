//! The running server when settings are changed in the app (ADR-0083). What requests are answered
//! with (the routes, their limits and the state) is made once from the configuration. When the
//! configuration changes it is made again and takes the place of the old one: requests under way
//! and open streams finish with what they started with, new ones get the new settings.

use std::sync::{Arc, RwLock, Weak};

use axum::Router;
use axum::extract::Request;
use bragnan_core::Error;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use crate::{AppState, router};

pub struct Live {
    current: RwLock<(AppState, Router)>,
    /// One change at a time, so that the last one saved is the last one taken up.
    changing: tokio::sync::Mutex<()>,
}

impl Live {
    pub fn new(state: AppState) -> Arc<Self> {
        Arc::new_cyclic(|me: &Weak<Live>| {
            let state = AppState {
                live: me.clone(),
                ..state
            };
            Self {
                current: RwLock::new((state.clone(), router(state))),
                changing: tokio::sync::Mutex::new(()),
            }
        })
    }

    pub fn state(&self) -> AppState {
        self.read().0
    }

    fn read(&self) -> (AppState, Router) {
        match self.current.read() {
            Ok(c) => c.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Reads the settings again and answers new requests with them.
    pub async fn reload(&self) -> Result<(), Error> {
        let _one = self.changing.lock().await;
        let state = self.state();
        let cfg = state.environment.load(state.db.system(), &state.envelope).await?;
        let state = state.reconfigured(cfg);
        let next = (state.clone(), router(state));
        match self.current.write() {
            Ok(mut c) => *c = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
        tracing::info!("settings read again");
        Ok(())
    }

    /// Reads them again each time any process saves one, until `stop`. `seen`: the version the
    /// state was made from.
    pub async fn follow(self: Arc<Self>, seen: bragnan_settings::Version, stop: CancellationToken) {
        let pool = self.state().db.system().clone();
        bragnan_settings::watch(pool, seen, stop, || async {
            if let Err(e) = self.reload().await {
                tracing::error!(error = %e.message, "the new settings could not be read");
            }
        })
        .await;
    }

    /// The service to listen with: each request goes to the routes of the moment.
    pub fn service(self: &Arc<Self>) -> Router {
        let live = self.clone();
        Router::new().fallback(move |req: Request| {
            let now = live.read().1;
            async move {
                match now.oneshot(req).await {
                    Ok(answer) => answer,
                    Err(never) => match never {},
                }
            }
        })
    }
}
