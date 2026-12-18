//! Dokploy (checked against the source of v0.31.12, needs 0.29.0): a *compose* of its API, whose
//! environment is one text. The text is read, the lines of Bragnan's two variables are changed and
//! the rest is sent back as it was.
//!
//! API keys have no scopes: a key does what its user may do.
//!
//! Domains (ADR-0075): those of the `web` service are listed with `domain.byComposeId`, added with
//! `domain.create` and removed with `domain.delete`; Dokploy writes them into the Compose file's
//! labels at the next deployment. `BRAGNAN_PUBLIC_URL` follows the main one.

use bragnan_core::redact::Secret;
use bragnan_net::reqwest::Method;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::http::{Auth, Http, by_status};
use crate::{
    Deployment, Domains, Error, PlatformApi, Resource, Result, State, VERSION, Variable, valid_resource,
};

/// The template's service that has the domains, and its port.
const WEB: &str = "web";
const WEB_PORT: u16 = 3000;

/// A variable the template always sets: an environment without it is not the one to write back.
const LANDMARK: &str = "BRAGNAN_PUBLIC_URL";

pub(crate) struct Dokploy {
    http: Http,
    id: String,
}

async fn call(
    http: &Http,
    method: Method,
    procedure: &str,
    query: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Value> {
    let a = http.send(method, &["api", procedure], query, body).await?;
    match a.status {
        200 => Ok(a.body),
        // A bad key is refused before the API; with a good one, 401 means "not this one".
        401 if a.body["code"] == "UNAUTHORIZED" => Err(Error::Forbidden),
        s => Err(by_status(s)),
    }
}

fn resource(v: &Value) -> Option<Resource> {
    let id = v["composeId"].as_str().filter(|id| valid_resource(id))?;
    Some(Resource {
        id: id.to_owned(),
        name: v["name"].as_str().unwrap_or(id).to_owned(),
    })
}

pub(crate) async fn find(
    address: &str,
    token: Secret<String>,
    app_name: Option<&str>,
) -> Result<Vec<Resource>> {
    let http = Http::new(address, Auth::ApiKey, token)?;
    // Without the name Dokploy gave this deployment, only a key that sees one deployment tells.
    let mut query = vec![("limit", "100")];
    query.extend(app_name.map(|n| ("appName", n)));
    let found = call(&http, Method::GET, "compose.search", &query, None).await?;
    Ok(found["items"]
        .as_array()
        .ok_or(Error::Unexpected)?
        .iter()
        // The search matches a part of the name.
        .filter(|v| app_name.is_none_or(|n| v["appName"] == n))
        .filter_map(resource)
        .collect())
}

impl Dokploy {
    pub fn new(address: &str, token: Secret<String>, id: String) -> Result<Self> {
        Ok(Self {
            http: Http::new(address, Auth::ApiKey, token)?,
            id,
        })
    }

    async fn compose(&self) -> Result<Value> {
        let v = call(
            &self.http,
            Method::GET,
            "compose.one",
            &[("composeId", &self.id)],
            None,
        )
        .await?;
        (v["composeId"] == self.id.as_str())
            .then_some(v)
            .ok_or(Error::Unexpected)
    }

    /// The environment, only when it is certainly whole: it is sent back in full.
    fn environment(compose: &Value) -> Result<&str> {
        let env = compose["env"].as_str().unwrap_or_default();
        let whole = read(env, LANDMARK).is_some_and(|v| !v.is_empty());
        // Without the .env file, Compose does not see the variables.
        if !whole || compose["createEnvFile"] == false {
            return Err(Error::Refused);
        }
        Ok(env)
    }
}

fn key_of(line: &str) -> Option<&str> {
    line.split_once('=').map(|(k, _)| k.trim())
}

fn read<'a>(env: &'a str, name: &str) -> Option<&'a str> {
    env.lines()
        .rfind(|l| key_of(l) == Some(name))
        .and_then(|l| l.split_once('='))
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']))
}

/// `env` with `name` set to `value`; every other line is kept as it is, comments included.
fn write(env: &str, name: &str, value: &str) -> String {
    let line = format!("{name}={value}");
    let mut found = false;
    let mut lines: Vec<&str> = env
        .split('\n')
        .map(|l| {
            if key_of(l) == Some(name) {
                found = true;
                line.as_str()
            } else {
                l
            }
        })
        .collect();
    if !found {
        let at = lines.len() - usize::from(lines.last().is_some_and(|l| l.is_empty()));
        lines.insert(at, &line);
    }
    lines.join("\n")
}

impl PlatformApi for Dokploy {
    fn test(&self) -> BoxFuture<'_, Result<Resource>> {
        Box::pin(async move {
            let compose = self.compose().await?;
            Self::environment(&compose)?;
            // Dokploy has no way to ask whether a key may write or deploy without doing it.
            call(
                &self.http,
                Method::GET,
                "deployment.allByCompose",
                &[("composeId", &self.id)],
                None,
            )
            .await?;
            resource(&compose).ok_or(Error::Unexpected)
        })
    }

    fn version(&self) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            let compose = self.compose().await?;
            Ok(read(compose["env"].as_str().unwrap_or_default(), VERSION).map(str::to_owned))
        })
    }

    fn set(&self, variables: Vec<Variable>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let compose = self.compose().await?;
            let env = variables
                .iter()
                .fold(Self::environment(&compose)?.to_owned(), |env, v| {
                    write(&env, v.name(), &v.value())
                });
            call(
                &self.http,
                Method::POST,
                "compose.saveEnvironment",
                &[],
                Some(&json!({ "composeId": self.id, "env": env })),
            )
            .await?;
            Ok(())
        })
    }

    fn deploy(&self) -> BoxFuture<'_, Result<Deployment>> {
        Box::pin(async move {
            let requested_at = OffsetDateTime::now_utc();
            call(
                &self.http,
                Method::POST,
                "compose.redeploy",
                &[],
                Some(&json!({ "composeId": self.id, "title": "Asked by Bragnan" })),
            )
            .await?;
            Ok(Deployment {
                id: None,
                requested_at,
            })
        })
    }

    fn domains<'a>(&'a self, domains: &'a Domains) -> BoxFuture<'a, Result<Deployment>> {
        Box::pin(async move {
            let compose = self.compose().await?;
            let env = Self::environment(&compose)?.to_owned();
            let listed = call(
                &self.http,
                Method::GET,
                "domain.byComposeId",
                &[("composeId", &self.id)],
                None,
            )
            .await?;
            let web: Vec<(String, String)> = listed
                .as_array()
                .ok_or(Error::Unexpected)?
                .iter()
                .filter(|d| d["serviceName"] == WEB)
                .filter_map(|d| {
                    Some((
                        d["domainId"].as_str()?.to_owned(),
                        d["host"].as_str()?.to_ascii_lowercase(),
                    ))
                })
                .collect();
            for host in domains.all() {
                if web.iter().any(|(_, h)| h == host) {
                    continue;
                }
                call(
                    &self.http,
                    Method::POST,
                    "domain.create",
                    &[],
                    Some(&json!({
                        "host": host, "path": "/", "port": WEB_PORT, "https": true,
                        "certificateType": "letsencrypt", "composeId": self.id,
                        "serviceName": WEB, "domainType": "compose",
                    })),
                )
                .await?;
            }
            for (id, host) in &web {
                if !domains.all().any(|h| h == host) && valid_resource(id) {
                    call(
                        &self.http,
                        Method::POST,
                        "domain.delete",
                        &[],
                        Some(&json!({ "domainId": id })),
                    )
                    .await?;
                }
            }
            let url = format!("https://{}", domains.main());
            if read(&env, LANDMARK) != Some(url.as_str()) {
                call(
                    &self.http,
                    Method::POST,
                    "compose.saveEnvironment",
                    &[],
                    Some(&json!({ "composeId": self.id, "env": write(&env, LANDMARK, &url) })),
                )
                .await?;
            }
            self.deploy().await
        })
    }

    fn deployment<'a>(&'a self, deployment: &'a Deployment) -> BoxFuture<'a, Result<State>> {
        Box::pin(async move {
            let list = call(
                &self.http,
                Method::GET,
                "deployment.allByCompose",
                &[("composeId", &self.id)],
                None,
            )
            .await?;
            // The answer to a deployment has no id: it is the first one made since. The clocks of
            // the two can differ a little.
            let since = deployment.requested_at - Duration::seconds(5);
            let ours = list
                .as_array()
                .ok_or(Error::Unexpected)?
                .iter()
                .filter_map(|d| {
                    let at = OffsetDateTime::parse(d["createdAt"].as_str()?, &Rfc3339).ok()?;
                    (at >= since).then_some((at, d["status"].as_str().unwrap_or_default()))
                })
                .min_by_key(|(at, _)| *at);
            Ok(match ours {
                Some((_, "done")) => State::Succeeded,
                Some((_, "error" | "cancelled")) => State::Failed,
                // Waiting in the queue, or running.
                _ => State::Running,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &str = "# mine\nBRAGNAN_PUBLIC_URL=https://b.example.org\nBRAGNAN_VERSION=\"0.2.0\"\nBRAGNAN_MASTER_KEY=a+/b==\n";

    #[test]
    fn only_the_line_of_the_variable_changes() {
        assert_eq!(read(ENV, "BRAGNAN_VERSION"), Some("0.2.0"));
        assert_eq!(
            write(ENV, "BRAGNAN_VERSION", "0.3.0"),
            ENV.replace("\"0.2.0\"", "0.3.0")
        );
        assert_eq!(
            write(ENV, "COMPOSE_PROFILES", "voice"),
            format!("{ENV}COMPOSE_PROFILES=voice\n")
        );
        assert_eq!(write("A=1", "COMPOSE_PROFILES", ""), "A=1\nCOMPOSE_PROFILES=");
        // A name that only begins the same is another variable.
        let other = "BRAGNAN_VERSION_NOTE=x";
        assert!(write(other, "BRAGNAN_VERSION", "0.3.0").starts_with("BRAGNAN_VERSION_NOTE=x\n"));
    }
}
