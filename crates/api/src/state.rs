use std::{sync::Arc, time::Duration};

use bragnan_core::config::Config;
use bragnan_db::Db;
use bragnan_queue::Queue;

use crate::ratelimit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Db,
    pub queue: Queue,
    pub auth_limiter: Arc<RateLimiter>,
}

impl AppState {
    pub fn new(cfg: Config, db: Db) -> Self {
        Self {
            cfg: Arc::new(cfg),
            queue: Queue::new(db.clone()),
            db,
            // 10 attempts per 5 minutes per (ip, route) — generous for humans, slow for brute force.
            auth_limiter: Arc::new(RateLimiter::new(10, Duration::from_secs(300))),
        }
    }
}
