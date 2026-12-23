//! Lists the skills that come with Bragnan (`skills/<name>/…`, ADR-0088) so that they are part of
//! the binary, and takes from the catalogs of the web app what people read of each tool, so that a
//! request finds its tools in the language it is written in.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// The name and the sentence of every tool, by language: `{"fr": {"send_email": "Envoyer un e-mail. …"}}`.
fn tool_words(out: &Path) -> io::Result<()> {
    let messages = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../packages/i18n/messages");
    println!("cargo:rerun-if-changed={}", messages.display());
    let mut all = serde_json::Map::new();
    for entry in fs::read_dir(messages)? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(locale) = path.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        let catalog: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        let tools = &catalog["tools"];
        let words = tools["names"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(tool, name)| {
                let (name, about) = (name.as_str(), tools["about"][tool].as_str());
                let text = format!("{}. {}", name.unwrap_or_default(), about.unwrap_or_default());
                (tool.clone(), text.into())
            })
            .collect::<serde_json::Map<_, _>>();
        all.insert(locale.to_owned(), words.into());
    }
    fs::write(out.join("tool_words.json"), serde_json::to_vec(&all)?)
}

fn main() -> io::Result<()> {
    tool_words(Path::new(&env::var("OUT_DIR").unwrap_or_default()))?;
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("../../skills");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut all = Vec::new();
    files(&root, &mut all)?;
    all.sort();
    let mut code = String::from("pub static FILES: &[(&str, &str)] = &[\n");
    for path in all {
        let name = path
            .strip_prefix(&root)
            .map_err(io::Error::other)?
            .to_string_lossy()
            .replace('\\', "/");
        let full = path.canonicalize()?;
        let _ = writeln!(code, "    ({name:?}, include_str!({full:?})),");
    }
    code.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap_or_default()).join("shipped_skills.rs"),
        code,
    )
}
