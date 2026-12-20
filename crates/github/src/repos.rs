//! What the agent's tools do in a repository (ADR-0078), always with the person's own token: read
//! a file or a folder, search code, commit files to a branch through the Git Data API (no git
//! binary, no force), open a pull request, comment on an issue or a pull request.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde_json::{Value, json};

use crate::account::{self, Repository};
use crate::http::{self, enc, enc_path};
use crate::{Failure, Settings, valid_branch, valid_repository};

/// Largest file read or written, in bytes.
pub const MAX_FILE: usize = 1024 * 1024;
/// Files changed in one commit, at most.
pub const MAX_FILES: usize = 100;
/// Entries of a folder listed, at most.
const MAX_ENTRIES: usize = 300;

pub struct Ctx<'a> {
    pub db: &'a Db,
    pub env: &'a Envelope,
    pub settings: &'a Settings,
    pub scope: Scope,
}

impl Ctx<'_> {
    async fn get(&self, path: &str) -> Result<Value, Error> {
        account::get(self.db, self.env, self.settings, self.scope, path).await
    }

    async fn send(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: &Value,
    ) -> Result<Value, Error> {
        account::send(
            self.db,
            self.env,
            self.settings,
            self.scope,
            method,
            path,
            Some(body),
        )
        .await
    }

    async fn raw(&self, path: &str) -> Result<http::Reply, Error> {
        account::send_raw(
            self.db,
            self.env,
            self.settings,
            self.scope,
            http::get(),
            path,
            None,
        )
        .await
    }
}

fn repo_path(full: &str) -> Result<String, Failure> {
    if !valid_repository(full) {
        return Err(Failure::Rejected("not a repository name (owner/name)".into()));
    }
    let (owner, name) = full.split_once('/').unwrap_or_default();
    Ok(format!("/repos/{}/{}", enc(owner), enc(name)))
}

/// A path inside a repository: relative, no `.` or `..` segments, 400 characters at most.
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 400
        && !p.starts_with('/')
        && !p.ends_with('/')
        && p.split('/')
            .all(|s| !s.is_empty() && s != "." && s != ".." && s != ".git")
        && !p.chars().any(|c| c.is_control() || c == '\\')
}

pub async fn repository(ctx: &Ctx<'_>, full: &str) -> Result<Repository, Error> {
    let v = ctx.get(&repo_path(full)?).await?;
    Ok(account::repository(&v).ok_or(Failure::InvalidResponse)?)
}

/// The names of a repository's branches, the default one first (100 a page, 500 at most).
pub async fn branches(ctx: &Ctx<'_>, full: &str) -> Result<Vec<String>, Error> {
    let path = repo_path(full)?;
    let default = repository(ctx, full).await?.default_branch;
    let mut names: Vec<String> = Vec::new();
    for page in 1..=5 {
        let v = ctx
            .get(&format!("{path}/branches?per_page=100&page={page}"))
            .await?;
        let found = v.as_array().ok_or(Failure::InvalidResponse)?;
        names.extend(found.iter().filter_map(|b| b["name"].as_str()).map(str::to_owned));
        if found.len() < 100 {
            break;
        }
    }
    // Others in the order GitHub gives them: by name.
    names.sort_by_key(|n| *n != default);
    Ok(names)
}

/// An entry of a folder.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// `file`, `dir`, `symlink` or `submodule`.
    pub kind: String,
    pub size: i64,
}

/// What `read` found.
#[derive(Debug, Clone)]
pub enum Read {
    /// A text file.
    File {
        path: String,
        text: String,
        html_url: String,
    },
    /// A file that is not text, or too large to show.
    Binary {
        path: String,
        size: i64,
        html_url: String,
    },
    Folder {
        path: String,
        entries: Vec<Entry>,
        truncated: bool,
    },
}

/// A file or a folder at `git_ref` (a branch, tag or commit; the default branch when absent).
pub async fn read(ctx: &Ctx<'_>, full: &str, path: &str, git_ref: Option<&str>) -> Result<Read, Error> {
    let base = repo_path(full)?;
    let path = path.trim_matches('/');
    if !path.is_empty() && !valid_path(path) {
        return Err(Failure::Rejected("not a path in the repository".into()).into());
    }
    let mut url = format!("{base}/contents/{}", enc_path(path));
    if let Some(r) = git_ref.filter(|r| !r.is_empty()) {
        if !valid_branch(r) {
            return Err(Failure::Rejected("not a branch, tag or commit".into()).into());
        }
        url.push_str(&format!("?ref={}", enc(r)));
    }
    let v = ctx.get(&url).await?;
    if let Some(items) = v.as_array() {
        let entries: Vec<Entry> = items
            .iter()
            .take(MAX_ENTRIES)
            .filter_map(|e| {
                Some(Entry {
                    name: e["name"].as_str()?.chars().take(200).collect(),
                    path: e["path"].as_str()?.chars().take(400).collect(),
                    kind: e["type"].as_str().unwrap_or("file").chars().take(20).collect(),
                    size: e["size"].as_i64().unwrap_or(0),
                })
            })
            .collect();
        return Ok(Read::Folder {
            path: path.to_owned(),
            truncated: items.len() > MAX_ENTRIES,
            entries,
        });
    }
    let html_url: String = v["html_url"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(400)
        .collect();
    let size = v["size"].as_i64().unwrap_or(0);
    let content = v["content"].as_str().unwrap_or_default();
    let bytes = if v["encoding"].as_str() == Some("base64") && size as usize <= MAX_FILE {
        let clean: String = content.chars().filter(|c| !c.is_whitespace()).collect();
        STANDARD.decode(clean.as_bytes()).ok()
    } else {
        None
    };
    match bytes.and_then(|b| String::from_utf8(b).ok()) {
        Some(text) if !text.contains('\0') => Ok(Read::File {
            path: path.to_owned(),
            text,
            html_url,
        }),
        _ => Ok(Read::Binary {
            path: path.to_owned(),
            size,
            html_url,
        }),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub path: String,
    pub html_url: String,
}

/// Code search inside one repository (GitHub searches the default branch only).
pub async fn search(ctx: &Ctx<'_>, full: &str, query: &str) -> Result<(i64, Vec<Hit>), Error> {
    repo_path(full)?;
    let q = query.trim();
    if q.is_empty() || q.len() > 200 || q.contains("repo:") || q.contains("org:") || q.contains("user:") {
        return Err(
            Failure::Rejected("a search of 1 to 200 characters, inside the repository".into()).into(),
        );
    }
    let v = ctx
        .get(&format!(
            "/search/code?per_page=30&q={}",
            enc(&format!("{q} repo:{full}"))
        ))
        .await?;
    let hits = v["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|i| {
                    Some(Hit {
                        path: i["path"].as_str()?.chars().take(400).collect(),
                        html_url: i["html_url"]
                            .as_str()
                            .unwrap_or_default()
                            .chars()
                            .take(400)
                            .collect(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((v["total_count"].as_i64().unwrap_or(0), hits))
}

/// A file to write (`Some` content, text) or remove (`None`).
#[derive(Debug, Clone)]
pub struct Change {
    pub path: String,
    pub content: Option<String>,
}

pub fn check_changes(changes: &[Change]) -> Result<(), Failure> {
    if changes.is_empty() || changes.len() > MAX_FILES {
        return Err(Failure::Rejected(format!("1 to {MAX_FILES} files per commit")));
    }
    let mut seen = std::collections::HashSet::new();
    for c in changes {
        if !valid_path(&c.path) {
            return Err(Failure::Rejected(format!(
                "not a path in the repository: {}",
                c.path
            )));
        }
        if !seen.insert(c.path.as_str()) {
            return Err(Failure::Rejected(format!("the same path twice: {}", c.path)));
        }
        if c.content.as_ref().is_some_and(|t| t.len() > MAX_FILE) {
            return Err(Failure::TooLarge);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Committed {
    pub sha: String,
    pub branch: String,
    pub html_url: String,
    /// The branch was made for this commit (from the default branch).
    pub new_branch: bool,
}

fn sha_of(v: &Value, pointer: &str) -> Result<String, Failure> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .filter(|s| s.len() >= 40 && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
        .ok_or(Failure::InvalidResponse)
}

/// The commit a branch points at, if the branch exists.
async fn head(ctx: &Ctx<'_>, base: &str, branch: &str) -> Result<Option<String>, Error> {
    let r = ctx
        .raw(&format!("{base}/git/ref/heads/{}", enc_path(branch)))
        .await?;
    match r.status {
        200 => Ok(Some(sha_of(&r.body, "/object/sha")?)),
        // 409: the repository is empty.
        404 | 409 => Ok(None),
        _ => Err(r.checked().err().unwrap_or(Failure::InvalidResponse).into()),
    }
}

/// Writes and removes files on `branch` in one commit. A branch that does not exist is made from
/// the default branch. The default branch itself is refused unless `allow_default` (the person's
/// own action on screen, never a tool).
pub async fn commit(
    ctx: &Ctx<'_>,
    full: &str,
    branch: &str,
    message: &str,
    changes: &[Change],
    allow_default: bool,
) -> Result<Committed, Error> {
    let base = repo_path(full)?;
    if !valid_branch(branch) {
        return Err(Failure::Rejected("not a branch name".into()).into());
    }
    check_changes(changes)?;
    let message = message.trim();
    if message.is_empty() || message.len() > 2000 {
        return Err(Failure::Rejected("a commit message of 1 to 2000 characters".into()).into());
    }
    let repo = repository(ctx, full).await?;
    if !repo.can_push {
        return Err(Failure::Forbidden.into());
    }
    if branch == repo.default_branch && !allow_default {
        return Err(Failure::Rejected(format!(
            "{branch} is the default branch: commit to another branch and open a pull request"
        ))
        .into());
    }
    let (parent, new_branch) = match head(ctx, &base, branch).await? {
        Some(sha) => (sha, false),
        None => match head(ctx, &base, &repo.default_branch).await? {
            Some(sha) => (sha, true),
            None => {
                return Err(
                    Failure::Rejected("the repository is empty: add a first file on GitHub".into()).into(),
                );
            }
        },
    };
    let sha = commit_on(ctx, &base, &parent, message, tree_items(changes), true).await?;
    if new_branch {
        ctx.send(
            http::post(),
            &format!("{base}/git/refs"),
            &json!({ "ref": format!("refs/heads/{branch}"), "sha": sha }),
        )
        .await?;
    } else {
        ctx.send(
            http::patch(),
            &format!("{base}/git/refs/heads/{}", enc_path(branch)),
            &json!({ "sha": sha, "force": false }),
        )
        .await?;
    }
    Ok(Committed {
        html_url: format!("{}/{}/commit/{sha}", ctx.settings.web_url, full),
        sha,
        branch: branch.to_owned(),
        new_branch,
    })
}

fn tree_items(changes: &[Change]) -> Vec<Value> {
    changes
        .iter()
        .map(|c| match &c.content {
            Some(text) => json!({ "path": c.path, "mode": "100644", "type": "blob", "content": text }),
            None => json!({ "path": c.path, "mode": "100644", "type": "blob", "sha": null }),
        })
        .collect()
}

/// A tree (on top of the parent's when `on_parent`, else exactly `items`) and its commit.
async fn commit_on(
    ctx: &Ctx<'_>,
    base: &str,
    parent: &str,
    message: &str,
    items: Vec<Value>,
    on_parent: bool,
) -> Result<String, Error> {
    let mut body = json!({ "tree": items });
    if on_parent {
        let c = ctx.get(&format!("{base}/git/commits/{parent}")).await?;
        body["base_tree"] = json!(sha_of(&c, "/tree/sha")?);
    }
    let tree = ctx
        .send(http::post(), &format!("{base}/git/trees"), &body)
        .await?;
    let tree = sha_of(&tree, "/sha")?;
    let c = ctx
        .send(
            http::post(),
            &format!("{base}/git/commits"),
            &json!({ "message": message, "tree": tree, "parents": [parent] }),
        )
        .await?;
    Ok(sha_of(&c, "/sha")?)
}

/// Pushes a whole set of files as one commit whose tree is exactly those files (an app draft).
/// `expected` is the commit Bragnan pushed last: if the branch points elsewhere, nothing is pushed
/// (`Diverged`) unless `anyway`. An empty repository gets its first file through the contents API.
pub async fn snapshot(
    ctx: &Ctx<'_>,
    full: &str,
    branch: &str,
    message: &str,
    files: &[(String, String)],
    expected: Option<&str>,
    anyway: bool,
) -> Result<String, Error> {
    let base = repo_path(full)?;
    if !valid_branch(branch) {
        return Err(Failure::Rejected("not a branch name".into()).into());
    }
    let changes: Vec<Change> = files
        .iter()
        .map(|(p, t)| Change {
            path: p.clone(),
            content: Some(t.clone()),
        })
        .collect();
    check_changes(&changes)?;
    let current = head(ctx, &base, branch).await?;
    if let (Some(expected), Some(current)) = (expected, current.as_deref())
        && expected != current
        && !anyway
    {
        return Err(Failure::Diverged.into());
    }
    let parent = match current {
        Some(sha) => sha,
        None => {
            // An empty repository (or a new branch of one): the contents API makes the first
            // commit, which also makes the branch.
            let repo = repository(ctx, full).await?;
            match head(ctx, &base, &repo.default_branch).await? {
                Some(sha) if branch != repo.default_branch => {
                    ctx.send(
                        http::post(),
                        &format!("{base}/git/refs"),
                        &json!({ "ref": format!("refs/heads/{branch}"), "sha": sha }),
                    )
                    .await?;
                    sha
                }
                _ => {
                    let (path, text) = &files[0];
                    let v = ctx
                        .send(
                            http::put(),
                            &format!("{base}/contents/{}", enc_path(path)),
                            &json!({ "message": message, "content": STANDARD.encode(text.as_bytes()), "branch": branch }),
                        )
                        .await?;
                    sha_of(&v, "/commit/sha")?
                }
            }
        }
    };
    let sha = commit_on(ctx, &base, &parent, message, tree_items(&changes), false).await?;
    ctx.send(
        http::patch(),
        &format!("{base}/git/refs/heads/{}", enc_path(branch)),
        &json!({ "sha": sha, "force": false }),
    )
    .await?;
    Ok(sha)
}

#[derive(Debug, Clone, Serialize)]
pub struct Opened {
    pub number: i64,
    pub html_url: String,
}

/// Opens a pull request from `head` into `base_branch` (the default branch when absent).
pub async fn pull_request(
    ctx: &Ctx<'_>,
    full: &str,
    head_branch: &str,
    base_branch: Option<&str>,
    title: &str,
    body: &str,
    draft: bool,
) -> Result<Opened, Error> {
    let base = repo_path(full)?;
    let base_branch = match base_branch {
        Some(b) => b.to_owned(),
        None => repository(ctx, full).await?.default_branch,
    };
    if !valid_branch(head_branch) || !valid_branch(&base_branch) {
        return Err(Failure::Rejected("not a branch name".into()).into());
    }
    let title = title.trim();
    if title.is_empty() || title.len() > 256 || body.len() > 60_000 {
        return Err(Failure::Rejected("a title of 1 to 256 characters and a text under 60000".into()).into());
    }
    let v = ctx
        .send(
            http::post(),
            &format!("{base}/pulls"),
            &json!({ "title": title, "head": head_branch, "base": base_branch, "body": body, "draft": draft }),
        )
        .await?;
    Ok(Opened {
        number: v["number"].as_i64().ok_or(Failure::InvalidResponse)?,
        html_url: v["html_url"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(400)
            .collect(),
    })
}

/// Comments on an issue or a pull request.
pub async fn comment(ctx: &Ctx<'_>, full: &str, number: i64, body: &str) -> Result<String, Error> {
    let base = repo_path(full)?;
    if number <= 0 {
        return Err(Failure::Rejected("not an issue or pull request number".into()).into());
    }
    if body.trim().is_empty() || body.len() > 60_000 {
        return Err(Failure::Rejected("a comment of 1 to 60000 characters".into()).into());
    }
    let v = ctx
        .send(
            http::post(),
            &format!("{base}/issues/{number}/comments"),
            &json!({ "body": body }),
        )
        .await?;
    Ok(v["html_url"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(400)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_repository() {
        assert!(valid_path("src/main.rs"));
        assert!(valid_path(".github/workflows/ci.yml"));
        assert!(!valid_path("/etc/passwd"));
        assert!(!valid_path("a/../b"));
        assert!(!valid_path(".git/config"));
        assert!(!valid_path("a//b"));
        assert!(!valid_path("a\\b"));
        assert!(!valid_path("dir/"));
    }

    #[test]
    fn commits_are_bounded() {
        let one = |p: &str| Change {
            path: p.into(),
            content: Some("x".into()),
        };
        assert!(check_changes(&[one("a"), one("b")]).is_ok());
        assert!(check_changes(&[]).is_err());
        assert!(check_changes(&[one("a"), one("a")]).is_err());
        assert!(check_changes(&(0..101).map(|i| one(&format!("f{i}"))).collect::<Vec<_>>()).is_err());
        assert_eq!(
            check_changes(&[Change {
                path: "big".into(),
                content: Some("x".repeat(MAX_FILE + 1))
            }]),
            Err(Failure::TooLarge)
        );
    }
}
