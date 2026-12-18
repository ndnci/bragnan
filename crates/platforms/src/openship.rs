//! OpenShip (checked against the source and documentation of v2.1.2, needs 0.9.2): a *project* of
//! its API. Image names take no variables there, so a version is the tag of the images of
//! Bragnan's own services; only the tag changes, and only those services are deployed. Optional
//! services are not possible: the catalogue format has none.
//!
//! The token is limited to the project, with `read` and `write`.

use bragnan_core::redact::Secret;
use bragnan_net::reqwest::Method;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::http::{Auth, Http, by_status};
use crate::{Deployment, Error, PlatformApi, Resource, Result, State, Variable, valid_resource};

const IMAGES: [&str; 3] = ["bragnan-server", "bragnan-web", "bragnan-voice"];
/// Projects looked into to find this one: a token made as documented sees one.
const MAX_PROJECTS: usize = 20;

pub(crate) struct Openship {
    http: Http,
    id: String,
}

struct Ours {
    id: String,
    repository: String,
    name: String,
    tag: Option<String>,
}

/// `registry:5000/owner/name:tag@digest` as (`registry:5000/owner/name`, `name`, `tag`).
fn split_image(image: &str) -> (&str, &str, Option<&str>) {
    let image = image.split('@').next().unwrap_or_default();
    let start = image.rfind('/').map_or(0, |i| i + 1);
    match image[start..].split_once(':') {
        Some((name, tag)) => (&image[..start + name.len()], name, Some(tag)),
        None => (image, &image[start..], None),
    }
}

async fn call(http: &Http, method: Method, rest: &[&str], body: Option<&Value>) -> Result<Value> {
    let path = [&["api"], rest].concat();
    let a = http.send(method, &path, &[], body).await?;
    match a.status {
        200..=202 => Ok(a.body),
        s => Err(by_status(s)),
    }
}

async fn ours(http: &Http, project: &str) -> Result<Vec<Ours>> {
    let v = call(http, Method::GET, &["projects", project, "services"], None).await?;
    Ok(v["services"]
        .as_array()
        .ok_or(Error::Unexpected)?
        .iter()
        .filter_map(|s| {
            let (repository, name, tag) = split_image(s["image"].as_str()?);
            let id = s["id"].as_str().filter(|id| valid_resource(id))?;
            IMAGES.contains(&name).then(|| Ours {
                id: id.to_owned(),
                repository: repository.to_owned(),
                name: name.to_owned(),
                tag: tag.map(str::to_owned),
            })
        })
        .collect())
}

pub(crate) async fn find(address: &str, token: Secret<String>) -> Result<Vec<Resource>> {
    let http = Http::new(address, Auth::Bearer, token)?;
    let a = http
        .send(Method::GET, &["api", "projects"], &[("perPage", "100")], None)
        .await?;
    if a.status != 200 {
        return Err(by_status(a.status));
    }
    let mut found = Vec::new();
    for p in a.body["data"]
        .as_array()
        .ok_or(Error::Unexpected)?
        .iter()
        .take(MAX_PROJECTS)
    {
        let Some(id) = p["id"].as_str().filter(|id| valid_resource(id)) else {
            continue;
        };
        match ours(&http, id).await {
            Ok(services) if !services.is_empty() => found.push(Resource {
                id: id.to_owned(),
                name: p["name"].as_str().unwrap_or(id).to_owned(),
            }),
            Ok(_) | Err(Error::NotFound | Error::Forbidden) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

impl Openship {
    pub fn new(address: &str, token: Secret<String>, id: String) -> Result<Self> {
        Ok(Self {
            http: Http::new(address, Auth::Bearer, token)?,
            id,
        })
    }

    async fn services(&self) -> Result<Vec<Ours>> {
        let services = ours(&self.http, &self.id).await?;
        if services.is_empty() {
            // A project that does not run Bragnan is not this one.
            return Err(Error::NotFound);
        }
        Ok(services)
    }
}

impl PlatformApi for Openship {
    fn test(&self) -> BoxFuture<'_, Result<Resource>> {
        Box::pin(async move {
            let v = call(&self.http, Method::GET, &["projects", &self.id], None).await?;
            self.services().await?;
            Ok(Resource {
                id: self.id.clone(),
                name: v["data"]["name"].as_str().unwrap_or(&self.id).to_owned(),
            })
        })
    }

    fn version(&self) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            Ok(self
                .services()
                .await?
                .into_iter()
                .find(|s| s.name == "bragnan-server")
                .and_then(|s| s.tag))
        })
    }

    fn set(&self, variables: Vec<Variable>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let versions: Vec<String> = variables
                .iter()
                .map(|v| match v {
                    Variable::Version(v) => Ok(v.to_string()),
                    Variable::Services(_) => Err(Error::Refused),
                })
                .collect::<Result<_>>()?;
            let Some(version) = versions.last() else {
                return Ok(());
            };
            for s in self.services().await? {
                call(
                    &self.http,
                    Method::PATCH,
                    &["projects", &self.id, "services", &s.id],
                    Some(&json!({ "image": format!("{}:{version}", s.repository) })),
                )
                .await?;
            }
            Ok(())
        })
    }

    fn deploy(&self) -> BoxFuture<'_, Result<Deployment>> {
        Box::pin(async move {
            let ids: Vec<String> = self.services().await?.into_iter().map(|s| s.id).collect();
            let requested_at = OffsetDateTime::now_utc();
            let v = call(
                &self.http,
                Method::POST,
                &["deployments"],
                Some(&json!({ "projectId": self.id, "serviceIds": ids })),
            )
            .await?;
            let data = if v["data"].is_object() { &v["data"] } else { &v };
            // OpenShip waits for somebody to decide something in its dashboard.
            if data["awaiting_actions"] == true {
                return Err(Error::Refused);
            }
            let id = data["deployment_id"]
                .as_str()
                .filter(|id| valid_resource(id))
                .ok_or(Error::Unexpected)?;
            Ok(Deployment {
                id: Some(id.to_owned()),
                requested_at,
            })
        })
    }

    fn deployment<'a>(&'a self, deployment: &'a Deployment) -> BoxFuture<'a, Result<State>> {
        Box::pin(async move {
            let id = deployment.id.as_deref().ok_or(Error::NotFound)?;
            let v = call(&self.http, Method::GET, &["deployments", id, "build"], None).await?;
            let status = v["deploymentStatus"]
                .as_str()
                .or_else(|| v["status"].as_str())
                .ok_or(Error::Unexpected)?;
            Ok(match status {
                "ready" | "no_changes" => State::Succeeded,
                "failed" | "cancelled" | "partial_failure" | "rejected" | "action_required" => State::Failed,
                _ => State::Running,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_keeps_its_repository() {
        assert_eq!(
            split_image("ghcr.io/owner/bragnan-server:0.2.0"),
            ("ghcr.io/owner/bragnan-server", "bragnan-server", Some("0.2.0"))
        );
        assert_eq!(
            split_image("localhost:5000/bragnan-web"),
            ("localhost:5000/bragnan-web", "bragnan-web", None)
        );
        assert_eq!(
            split_image("ghcr.io/o/bragnan-web:0.2.0@sha256:aa"),
            ("ghcr.io/o/bragnan-web", "bragnan-web", Some("0.2.0"))
        );
        assert_eq!(split_image("postgres:17").1, "postgres");
    }
}
