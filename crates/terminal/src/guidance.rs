//! What the assistant follows in a topic, or in a shared space (ADR-0257): `bragnan instructions`.

use anyhow::{Result, ensure};
use serde_json::{Value, json};

use crate::show::{clean, short};
use crate::talk;
use crate::things::{self, Out, pick, rows, text};
use bragnan_paired::http::{Client, part};

#[derive(clap::Args)]
pub struct Args {
    /// The topic: its name or its id, as `bragnan topics` says them
    place: String,
    /// It is a shared space, not a topic
    #[arg(long)]
    space: bool,
    /// The instructions, in your own words: they replace those that are there
    #[arg(long)]
    text: Option<String>,
    /// The model that answers in this topic; `usual` for the one of everywhere else
    #[arg(long, conflicts_with = "space")]
    model: Option<String>,
    /// A file to refer to, among those of Bragnan
    #[arg(long, value_name = "FILE")]
    file: Vec<String>,
    /// A file it does not refer to any more
    #[arg(long, value_name = "FILE")]
    no_file: Vec<String>,
    /// A tool it does without there, by its name in `bragnan api GET /tools`
    #[arg(long, value_name = "TOOL")]
    without: Vec<String>,
    /// A tool it uses there again
    #[arg(long, value_name = "TOOL")]
    with: Vec<String>,
    /// Remove all of it
    #[arg(long, conflicts_with_all = ["text", "model", "file", "no_file", "without", "with"])]
    clear: bool,
}

impl Args {
    fn changes(&self) -> bool {
        self.clear
            || self.text.is_some()
            || self.model.is_some()
            || ![&self.file, &self.no_file, &self.without, &self.with]
                .iter()
                .all(|l| l.is_empty())
    }
}

pub async fn run(client: &mut Client, args: Args, out: Out) -> Result<()> {
    let (path, name) = if args.space {
        let me = client.get("/api/v1/me").await?;
        let shared: Vec<Value> = rows(&me["workspaces"])
            .iter()
            .filter(|w| text(w, "kind") != "personal")
            .cloned()
            .collect();
        let one = pick(&shared, &args.place, "id", "name")?;
        let path = format!("/api/v1/workspaces/{}/guidance", part(text(one, "id")));
        (path, clean(text(one, "name")))
    } else {
        let (id, title) = talk::topic(client, &args.place).await?;
        (format!("/api/v1/memory/contexts/{}/guidance", part(&id)), title)
    };
    let now = client.get(&path).await?;
    if !args.changes() {
        return show(&now, &name, out);
    }
    let body = if args.clear {
        json!({ "words": "", "tools_off": [], "files": [] })
    } else {
        changed(client, &now, &args).await?
    };
    let saved = client.put(&path, &body).await?;
    out.done(
        &saved,
        &if args.clear {
            format!(
                "Nothing particular is followed in “{}” any more.",
                short(&name, 60)
            )
        } else {
            format!("Followed in “{}” from the next request on.", short(&name, 60))
        },
    );
    Ok(())
}

/// What is there, with what was asked on top.
async fn changed(client: &mut Client, now: &Value, args: &Args) -> Result<Value> {
    let mut files: Vec<Value> = rows(&now["files"]).iter().map(|f| f["id"].clone()).collect();
    for said in &args.no_file {
        let gone = pick(rows(&now["files"]), said, "id", "name")?["id"].clone();
        files.retain(|f| *f != gone);
    }
    for said in &args.file {
        let id = things::file(client, said).await?["id"].clone();
        if !files.contains(&id) {
            files.push(id);
        }
    }
    let mut off: Vec<String> = rows(&now["tools_off"])
        .iter()
        .filter_map(|t| t.as_str().map(str::to_owned))
        .collect();
    for back in &args.with {
        ensure!(
            off.iter().any(|t| t == back),
            "it does not do without “{}” there",
            clean(back)
        );
        off.retain(|t| t != back);
    }
    for tool in &args.without {
        if !off.contains(tool) {
            off.push(tool.clone());
        }
    }
    let model = match args.model.as_deref() {
        None => json!({ "provider_id": now["provider_id"], "model": now["model"] }),
        Some("usual") => json!({ "provider_id": null, "model": null }),
        Some(said) => talk::model(client, said).await?,
    };
    Ok(json!({
        "words": args.text.as_deref().unwrap_or_else(|| text(now, "words")),
        "files": files,
        "tools_off": off,
        "provider_id": model["provider_id"],
        "model": model["model"],
    }))
}

fn show(now: &Value, name: &str, out: Out) -> Result<()> {
    let list = |v: &Value, field: Option<&str>| -> String {
        rows(v)
            .iter()
            .map(|x| clean(field.map_or_else(|| x.as_str().unwrap_or_default(), |f| text(x, f))))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut table = Vec::new();
    let mut line = |what: &str, said: String| {
        if !said.is_empty() {
            table.push(vec![what.to_owned(), said]);
        }
    };
    line("Instructions", clean(text(now, "words")));
    let model = clean(text(now, "model"));
    line(
        "Model",
        match now["model_problem"].is_null() {
            true => model,
            false => format!("{model} (can no longer be used: your usual model answers)"),
        },
    );
    line("Files", list(&now["files"], Some("name")));
    line("Without", list(&now["tools_off"], None));
    let none = format!("Nothing particular is followed in “{}”.", short(name, 60));
    out.list(now, &["", ""], table, &none);
    Ok(())
}
