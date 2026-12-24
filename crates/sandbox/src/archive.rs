//! The tar archives that carry a run into its container and its results out.
//!
//! In: `.lang`, `.timeout`, the program (`main.py`, `main.js` or `main.sh`) and `in/<name>`.
//! Out: `.stdout`, `.stderr`, `.exit` and the regular files under `out/`. Anything else in the
//! output (links, devices, hidden or badly named files) is ignored: the archive comes from code we
//! do not trust.

use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::{
    MAX_CODE, MAX_INPUT_BYTES, MAX_INPUT_FILES, MAX_OUTPUT_BYTES, MAX_OUTPUT_FILE, MAX_OUTPUT_FILES,
    MAX_STREAM, OutputFile, RunError, RunRequest, valid_name,
};

fn append(b: &mut tar::Builder<Vec<u8>>, path: &str, data: &[u8]) -> Result<(), RunError> {
    let mut h = tar::Header::new_ustar();
    h.set_size(data.len() as u64);
    h.set_mode(0o644);
    h.set_uid(65534);
    h.set_gid(65534);
    h.set_mtime(0);
    h.set_entry_type(tar::EntryType::Regular);
    b.append_data(&mut h, path, data).map_err(|_| RunError::Failed)
}

/// Checks a request and packs it. `timeout` is already clamped.
pub fn input(req: &RunRequest, timeout: u32) -> Result<Vec<u8>, RunError> {
    if req.code.trim().is_empty() {
        return Err(RunError::Invalid("The program is empty.".into()));
    }
    if req.code.len() > MAX_CODE {
        return Err(RunError::Invalid(format!(
            "The program is longer than {} KB.",
            MAX_CODE / 1024
        )));
    }
    if req.files.len() > MAX_INPUT_FILES {
        return Err(RunError::Invalid(format!(
            "At most {MAX_INPUT_FILES} input files."
        )));
    }
    let mut b = tar::Builder::new(Vec::new());
    append(&mut b, ".lang", req.language.as_str().as_bytes())?;
    append(&mut b, ".timeout", timeout.to_string().as_bytes())?;
    append(&mut b, req.language.main_file(), req.code.as_bytes())?;
    let mut total = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for f in &req.files {
        if !valid_name(&f.name) || !seen.insert(f.name.as_str()) {
            return Err(RunError::Invalid(format!("Invalid input file name: {}", f.name)));
        }
        let bytes = STANDARD
            .decode(f.content_base64.as_bytes())
            .map_err(|_| RunError::Invalid(format!("{} is not valid base64.", f.name)))?;
        total += bytes.len();
        if total > MAX_INPUT_BYTES {
            return Err(RunError::Invalid(format!(
                "Input files are larger than {} MB in all.",
                MAX_INPUT_BYTES / (1024 * 1024)
            )));
        }
        append(&mut b, &format!("in/{}", f.name), &bytes)?;
    }
    b.into_inner().map_err(|_| RunError::Failed)
}

/// What came back from the container.
#[derive(Debug, Default)]
pub struct Results {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub exit: Option<i32>,
    pub files: Vec<OutputFile>,
}

fn read_capped(r: &mut impl Read, cap: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let read = r.take(cap as u64 + 1).read_to_end(&mut buf).is_ok();
    let truncated = !read || buf.len() > cap;
    buf.truncate(cap);
    (buf, truncated)
}

/// Reads the results archive. Unknown or unsafe entries are skipped.
pub fn results(bytes: &[u8]) -> Result<Results, RunError> {
    let mut out = Results::default();
    let mut budget = MAX_OUTPUT_BYTES;
    let mut archive = tar::Archive::new(bytes);
    let entries = archive.entries().map_err(|_| RunError::Failed)?;
    for entry in entries {
        let mut entry = entry.map_err(|_| RunError::Failed)?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let Ok(path) = entry.path() else { continue };
        let path = path.to_string_lossy().trim_start_matches("./").to_owned();
        match path.as_str() {
            ".stdout" => (out.stdout, out.stdout_truncated) = read_capped(&mut entry, MAX_STREAM),
            ".stderr" => (out.stderr, out.stderr_truncated) = read_capped(&mut entry, MAX_STREAM),
            ".exit" => {
                let (raw, _) = read_capped(&mut entry, 16);
                out.exit = String::from_utf8_lossy(&raw).trim().parse().ok();
            }
            other => {
                let Some(name) = other.strip_prefix("out/") else {
                    continue;
                };
                if !valid_name(name) || out.files.len() >= MAX_OUTPUT_FILES {
                    continue;
                }
                let size = entry.header().size().unwrap_or(u64::MAX);
                let content = if size as usize <= MAX_OUTPUT_FILE && size as usize <= budget {
                    let (data, cut) = read_capped(&mut entry, MAX_OUTPUT_FILE);
                    budget -= data.len();
                    (!cut).then(|| STANDARD.encode(data))
                } else {
                    None
                };
                out.files.push(OutputFile {
                    name: name.to_owned(),
                    size,
                    content_base64: content,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{InputFile, Language};

    fn req(files: Vec<InputFile>) -> RunRequest {
        RunRequest {
            language: Language::Python,
            code: "print(1)".into(),
            files,
            timeout_secs: None,
            network: false,
            allow: None,
            out: None,
        }
    }

    fn names(tar_bytes: &[u8]) -> Vec<String> {
        tar::Archive::new(tar_bytes)
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn input_holds_the_program_and_its_files() {
        let t = input(
            &req(vec![InputFile {
                name: "data/a.csv".into(),
                content_base64: STANDARD.encode("x,y"),
            }]),
            30,
        )
        .unwrap();
        assert_eq!(names(&t), vec![".lang", ".timeout", "main.py", "in/data/a.csv"]);
    }

    #[test]
    fn bad_inputs_are_refused() {
        let file = |name: &str, b64: &str| InputFile {
            name: name.into(),
            content_base64: b64.into(),
        };
        assert!(input(&req(vec![file("../x", "")]), 30).is_err());
        assert!(input(&req(vec![file("a", "not base64!")]), 30).is_err());
        assert!(input(&req(vec![file("a", ""), file("a", "")]), 30).is_err());
        let mut empty = req(vec![]);
        empty.code = "  ".into();
        assert!(input(&empty, 30).is_err());
        let mut long = req(vec![]);
        long.code = "#".repeat(MAX_CODE + 1);
        assert!(input(&long, 30).is_err());
    }

    fn entry(b: &mut tar::Builder<Vec<u8>>, path: &str, data: &[u8], kind: tar::EntryType) {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_entry_type(kind);
        h.set_cksum();
        b.append_data(&mut h, path, data).unwrap();
    }

    #[test]
    fn results_keep_only_safe_regular_files_within_limits() {
        let mut b = tar::Builder::new(Vec::new());
        entry(
            &mut b,
            "./.stdout",
            &vec![b'a'; MAX_STREAM + 10],
            tar::EntryType::Regular,
        );
        entry(&mut b, ".stderr", b"oops", tar::EntryType::Regular);
        entry(&mut b, ".exit", b"3\n", tar::EntryType::Regular);
        entry(&mut b, "out/chart.svg", b"<svg/>", tar::EntryType::Regular);
        entry(&mut b, "out/.hidden", b"x", tar::EntryType::Regular);
        entry(
            &mut b,
            "out/big.bin",
            &vec![0; MAX_OUTPUT_FILE + 1],
            tar::EntryType::Regular,
        );
        entry(&mut b, "elsewhere.txt", b"x", tar::EntryType::Regular);
        let r = results(&b.into_inner().unwrap()).unwrap();
        assert_eq!(r.stdout.len(), MAX_STREAM);
        assert!(r.stdout_truncated);
        assert_eq!((r.stderr.as_slice(), r.stderr_truncated), (&b"oops"[..], false));
        assert_eq!(r.exit, Some(3));
        let files: Vec<(&str, bool)> = r
            .files
            .iter()
            .map(|f| (f.name.as_str(), f.content_base64.is_some()))
            .collect();
        assert_eq!(files, vec![("chart.svg", true), ("big.bin", false)]);
    }
}
