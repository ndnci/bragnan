//! Coolify (checked against the source of v4.7.12): a "Docker Compose Empty" deployment is a
//! *service* of its API, `<address>/api/v1/services/<uuid>`.
//!
//! The token needs `read`, `write` and `deploy`. Without `read:sensitive`, which Bragnan does not
//! ask for, Coolify leaves the values of variables out of its answers.
//!
//! Domains (ADR-0075): `PATCH /services/<uuid>` with `urls` (since v4.0.0-beta.461) replaces the
//! whole list of the `web` service; Coolify makes `SERVICE_URL_WEB`, which the template gives as
//! `BRAGNAN_PUBLIC_URL`, from the first one. Its proxy's labels change at the next full restart.

use bragnan_core::redact::Secret;
use bragnan_net::reqwest::Method;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use crate::http::{Answer, Auth, Http, by_status};
use crate::{Deployment, Domains, Error, PlatformApi, Resource, Result, State, VERSION, Variable};

/// The template's service that has the domains.
const WEB: &str = "web";

/// Coolify says nothing about a queued restart, and refreshes the state of a service about once
/// a minute: before these, "running" and "down" say nothing about the deployment.
const QUEUED: Duration = Duration::minutes(1);
const SETTLED: Duration = Duration::minutes(4);

pub(crate) struct Coolify {
    http: Http,
    uuid: String,
}

impl Coolify {
    pub fn new(address: &str, token: Secret<String>, uuid: String) -> Result<Self> {
        Ok(Self {
            http: Http::new(address, Auth::Bearer, token)?,
            uuid,
        })
    }

    async fn call(
        &self,
        method: Method,
        rest: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Answer> {
        let path = [&["api", "v1"], rest].concat();
        let answer = self.http.send(method, &path, query, body).await?;
        if answer.status == 403
            && answer.body["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("API is disabled"))
        {
            return Err(Error::ApiDisabled);
        }
        Ok(answer)
    }

    async fn service(&self) -> Result<Value> {
        let a = self
            .call(Method::GET, &["services", &self.uuid], &[], None)
            .await?;
        match a.status {
            200 if a.body.is_object() => Ok(a.body),
            200 => Err(Error::Unexpected),
            s => Err(by_status(s)),
        }
    }
}

/// `running:healthy` and the like, as a state; `None` for what says nothing yet.
fn state(status: &str, age: Duration) -> State {
    match status.split(':').next().unwrap_or_default() {
        "running" if age >= QUEUED => State::Succeeded,
        "exited" | "degraded" if age >= SETTLED => State::Failed,
        _ => State::Running,
    }
}

impl PlatformApi for Coolify {
    fn test(&self) -> BoxFuture<'_, Result<Resource>> {
        Box::pin(async move {
            let service = self.service().await?;
            // Both are refused for what they lack, after Coolify checked the permission: nothing
            // is written and nothing is deployed.
            let write = self
                .call(
                    Method::PATCH,
                    &["services", &self.uuid, "envs", "bulk"],
                    &[],
                    Some(&json!({ "data": [] })),
                )
                .await?;
            let deploy = self.call(Method::GET, &["deploy"], &[], None).await?;
            for status in [write.status, deploy.status] {
                if matches!(status, 401 | 403 | 404) {
                    return Err(by_status(status));
                }
            }
            Ok(Resource {
                id: self.uuid.clone(),
                name: service["name"].as_str().unwrap_or(&self.uuid).to_owned(),
            })
        })
    }

    fn version(&self) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            let a = self
                .call(Method::GET, &["services", &self.uuid, "envs"], &[], None)
                .await?;
            if a.status != 200 {
                return Err(by_status(a.status));
            }
            Ok(a.body
                .as_array()
                .ok_or(Error::Unexpected)?
                .iter()
                .find(|e| e["key"] == VERSION)
                .and_then(|e| e["value"].as_str())
                .map(str::to_owned))
        })
    }

    fn set(&self, variables: Vec<Variable>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let data: Vec<Value> = variables
                .iter()
                .map(|v| json!({ "key": v.name(), "value": v.value() }))
                .collect();
            let a = self
                .call(
                    Method::PATCH,
                    &["services", &self.uuid, "envs", "bulk"],
                    &[],
                    Some(&json!({ "data": data })),
                )
                .await?;
            match a.status {
                200 | 201 => Ok(()),
                s => Err(by_status(s)),
            }
        })
    }

    fn deploy(&self) -> BoxFuture<'_, Result<Deployment>> {
        Box::pin(async move {
            let requested_at = OffsetDateTime::now_utc();
            // `restart` downloads what is missing before it stops anything, and applies the
            // variables. `latest=false`: the images of the version, not a newer database.
            let a = self
                .call(
                    Method::POST,
                    &["services", &self.uuid, "restart"],
                    &[("latest", "false")],
                    None,
                )
                .await?;
            match a.status {
                200 => Ok(Deployment {
                    id: None,
                    requested_at,
                }),
                s => Err(by_status(s)),
            }
        })
    }

    fn domains<'a>(&'a self, domains: &'a Domains) -> BoxFuture<'a, Result<Deployment>> {
        Box::pin(async move {
            let url = domains
                .all()
                .map(|h| format!("https://{h}"))
                .collect::<Vec<_>>()
                .join(",");
            let a = self
                .call(
                    Method::PATCH,
                    &["services", &self.uuid],
                    &[],
                    Some(&json!({ "urls": [{ "name": WEB, "url": url }] })),
                )
                .await?;
            if a.status != 200 {
                return Err(by_status(a.status));
            }
            self.deploy().await
        })
    }

    fn deployment<'a>(&'a self, deployment: &'a Deployment) -> BoxFuture<'a, Result<State>> {
        Box::pin(async move {
            let service = self.service().await?;
            let age = OffsetDateTime::now_utc() - deployment.requested_at;
            Ok(state(service["status"].as_str().unwrap_or_default(), age))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_means_something_once_the_restart_had_time_to_run() {
        let s = |status: &str, secs: i64| state(status, Duration::seconds(secs));
        assert_eq!(
            s("running:healthy", 5),
            State::Running,
            "still the old containers"
        );
        assert_eq!(s("starting:unhealthy", 500), State::Running);
        assert_eq!(s("exited", 90), State::Running, "between the two versions");
        assert_eq!(s("running:healthy", 90), State::Succeeded);
        assert_eq!(s("running:unknown", 90), State::Succeeded);
        assert_eq!(s("exited", 300), State::Failed);
        assert_eq!(s("degraded:unhealthy", 300), State::Failed);
        assert_eq!(s("", 300), State::Running);
    }
}
