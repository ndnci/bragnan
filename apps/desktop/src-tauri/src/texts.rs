//! The texts of the app, in the language of the computer: `packages/i18n/messages/desktop`, one file per
//! language of Bragnan.

use std::sync::LazyLock;

use serde_json::Value;

macro_rules! catalogs {
    ($($code:literal)*) => {
        const CATALOGS: &[(&str, &str)] = &[$((
            $code,
            include_str!(concat!("../../../../packages/i18n/messages/desktop/", $code, ".json")),
        )),*];
    };
}
catalogs!("en" "fr" "es" "it" "de" "nl" "pt" "sv" "da" "nb" "fi" "zh" "ja" "ko" "ar" "hi" "az" "hy" "ka" "tr" "ru" "uk");

pub struct Texts {
    pub locale: &'static str,
    pub all: Value,
}

fn catalog(code: &str) -> Texts {
    let (locale, text) = CATALOGS.iter().find(|(c, _)| *c == code).unwrap_or(&CATALOGS[0]);
    Texts {
        locale,
        all: serde_json::from_str(text).unwrap_or_default(),
    }
}

/// `fr-CA`, `zh_Hans_CN`, `no`: the language of ours it is.
fn ours(system: &str) -> &str {
    match system.split(['-', '_', '.']).next().unwrap_or_default() {
        "no" | "nn" => "nb",
        code => code,
    }
}

pub static TEXTS: LazyLock<Texts> =
    LazyLock::new(|| catalog(ours(&sys_locale::get_locale().unwrap_or_default())));

/// The text at `path`, such as `tray.open`.
pub fn text(path: &str) -> String {
    let found = path.split('.').try_fold(&TEXTS.all, |at, part| at.get(part));
    found.and_then(Value::as_str).unwrap_or(path).to_owned()
}

/// The same, with a value in the place of its name.
pub fn filled(path: &str, name: &str, value: &str) -> String {
    text(path).replace(&format!("{{{name}}}"), value)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_language_of_bragnan_has_its_texts() {
        let list = include_str!("../../../../crates/core/src/locale.rs");
        let codes: Vec<&str> = list
            .lines()
            .filter_map(|l| l.strip_prefix("    (\"")?.get(..2))
            .collect();
        assert_eq!(codes, CATALOGS.iter().map(|(c, _)| *c).collect::<Vec<_>>());
        for code in codes {
            let texts = catalog(code);
            assert_eq!(texts.locale, code);
            assert!(texts.all["tray"]["quit"].is_string(), "{code}");
        }
    }

    // Only there: Git may write the file with the ends of lines of Windows.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_launcher_of_linux_opens_the_options_in_every_language() {
        let entry = include_str!("../linux.desktop");
        let (app, action) = entry.split_once("[Desktop Action options]").unwrap();
        assert!(app.contains("\nActions=options;\n"));
        assert!(action.contains(&format!("\nExec={{{{exec}}}} {}\n", crate::OPTIONS)));
        for (code, _) in CATALOGS {
            let texts = catalog(code);
            let name = texts.all["tray"]["settings"].as_str().unwrap();
            let line = match *code {
                "en" => format!("\nName={name}\n"),
                code => format!("\nName[{code}]={name}\n"),
            };
            assert!(action.contains(&line), "{line}");
        }
    }

    #[test]
    fn the_language_of_the_system_is_found() {
        for (system, code) in [
            ("fr-CA", "fr"),
            ("zh_Hans_CN", "zh"),
            ("nn-NO", "nb"),
            ("de_DE.UTF-8", "de"),
        ] {
            assert_eq!(ours(system), code);
        }
        assert_eq!(catalog("xx").locale, "en");
    }
}
