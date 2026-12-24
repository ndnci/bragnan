//! The picture of an app without an interface: an answer that uses it. The sandbox's browser takes it
//! as it takes those of an interface (`preview.json`, ADR-0032), from this page: no script, no
//! address, and every text of the draft is written as text.

use pulldown_cmark::{Event, Options, Parser, html};
use serde::Deserialize;

use crate::manifest::{Manifest, localized};

/// The page of an answer among the files the browser gets. A draft cannot hold this name: its files
/// come first in the folder of the interface or at the root, with letters, digits and dots.
pub const PAGE: &str = "__answer__.html";

/// What a person asks, the tool of the app Bragnan uses, and what it answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub question: String,
    /// The name of one of the app's tools.
    pub tool: String,
    /// The answer, in Markdown.
    pub text: String,
}

impl Answer {
    pub fn check(&self, m: &Manifest) -> Result<(), String> {
        if self.question.trim().is_empty() || self.text.trim().is_empty() {
            return Err("an answer has a question and a text".into());
        }
        if self.question.len() > 500 || self.text.len() > 4000 {
            return Err("a question has at most 500 characters and an answer 4000".into());
        }
        if !m.tools.iter().any(|t| t.name == self.tool) {
            return Err(format!("the app has no tool \"{}\"", self.tool));
        }
        Ok(())
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn markdown(text: &str) -> String {
    let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let events = Parser::new_ext(text, options).map(|e| match e {
        // HTML written in the draft is shown, not run.
        Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
        e => e,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

/// The page, in the look of Bragnan: the question, the app and its tool, the answer.
pub fn page(m: &Manifest, a: &Answer, theme: &str, locale: &str) -> String {
    let lang = locale.split(['-', '_']).next().unwrap_or("en");
    let rtl = matches!(lang, "ar" | "fa" | "he" | "ur");
    let tool = m
        .tools
        .iter()
        .find(|t| t.name == a.tool)
        .map_or(a.tool.as_str(), |t| localized(&t.title, lang));
    let icon = m
        .icon
        .as_ref()
        .map(|i| format!("<img src=\"{}\" alt=\"\">", escape(i)))
        .unwrap_or_default();
    format!(
        "<!doctype html><html lang=\"{}\" dir=\"{}\" class=\"{}\"><meta charset=\"utf-8\"><style>{STYLE}</style>\
         <body><main><p class=\"asked\">{}</p><p class=\"used\">{icon}<b>{}</b><span>{}</span></p>\
         <article>{}</article></main></body></html>",
        escape(lang),
        if rtl { "rtl" } else { "ltr" },
        if theme == "dark" { "dark" } else { "light" },
        escape(a.question.trim()),
        escape(localized(&m.name, lang)),
        escape(tool),
        markdown(&a.text),
    )
}

/// The page of an app made from an answer (ADR-0139), in the look of Bragnan: `text` is what its views
/// say with made-up values, `charts` are its pictures (PNG, in base64, and what each shows).
pub fn of_page(m: &Manifest, text: &str, charts: &[(String, String)], theme: &str, locale: &str) -> String {
    let lang = locale.split(['-', '_']).next().unwrap_or("en");
    let rtl = matches!(lang, "ar" | "fa" | "he" | "ur");
    let icon = m
        .icon
        .as_ref()
        .map(|i| format!("<img src=\"{}\" alt=\"\">", escape(i)))
        .unwrap_or_default();
    let charts: String = charts
        .iter()
        .map(|(png, title)| {
            format!(
                "<img class=\"chart\" src=\"data:image/png;base64,{}\" alt=\"{}\">",
                escape(png),
                escape(title)
            )
        })
        .collect();
    format!(
        "<!doctype html><html lang=\"{}\" dir=\"{}\" class=\"{}\"><meta charset=\"utf-8\"><style>{STYLE}</style>\
         <body><main><p class=\"used\">{icon}<b>{}</b></p><article>{}{charts}</article></main></body></html>",
        escape(lang),
        if rtl { "rtl" } else { "ltr" },
        if theme == "dark" { "dark" } else { "light" },
        escape(localized(&m.name, lang)),
        markdown(text),
    )
}

const STYLE: &str = "
:root{--bg:#f4f3f9;--card:#fff;--text:#1f1c33;--muted:#5d5875;--line:#e4e1f1;--accent:#5b4bbd;--on:#fff;--glow:#e3d8ff}
.dark{--bg:#0b0d13;--card:#171b26;--text:#eceaf6;--muted:#a5a1ba;--line:#2a2f3f;--accent:#7c6be0;--on:#fff;--glow:#241f45}
*{box-sizing:border-box}
html,body{margin:0;height:100%}
body{display:flex;align-items:center;justify-content:center;padding:32px;color:var(--text);
background:radial-gradient(circle at 80% 0,var(--glow),transparent 60%),var(--bg);
font:16px/1.55 Inter,system-ui,sans-serif;font-feature-settings:'zero'}
main{display:flex;flex-direction:column;gap:14px;width:100%;max-width:640px}
p{margin:0}
.asked{align-self:flex-end;max-width:85%;padding:10px 16px;border-radius:18px;border-end-end-radius:4px;
background:var(--accent);color:var(--on)}
.used{display:flex;align-items:center;gap:8px;flex-wrap:wrap;color:var(--muted);font-size:14px}
.used b{color:var(--text)}
.used img{width:28px;height:28px;border-radius:8px}
article{padding:20px 24px;border:1px solid var(--line);border-radius:20px;background:var(--card);
box-shadow:0 12px 40px rgb(40 30 90/.12)}
article>*{margin:0 0 12px}
article>:last-child{margin-bottom:0}
h1,h2,h3{font-size:17px}
ul,ol{padding-inline-start:22px}
li+li{margin-top:4px}
li:has(>input){list-style:none;margin-inline-start:-22px}
input{width:16px;height:16px;margin-inline-end:8px;vertical-align:-2px;accent-color:var(--accent)}
table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}
th,td{padding:8px 10px;border-bottom:1px solid var(--line);text-align:start}
th{color:var(--muted);font-size:14px;font-weight:600}
tr:last-child td{border-bottom:0}
article .chart{display:block;width:100%;border-radius:12px}
code{padding:1px 5px;border-radius:6px;background:var(--bg)}
";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::manifest;

    fn app() -> Manifest {
        Manifest::parse(include_bytes!("../../../examples/apps/shopping/manifest.json")).unwrap()
    }

    fn answer(text: &str) -> Answer {
        Answer {
            question: "Add <b>bread</b>".into(),
            tool: "add_items".into(),
            text: text.into(),
        }
    }

    #[test]
    fn the_answer_is_drawn_and_nothing_of_it_runs() {
        let a = answer("Done:\n\n| Item | Quantity |\n|---|---|\n| Bread | 1 |\n\n<script>alert(1)</script>");
        a.check(&app()).unwrap();
        let p = page(&app(), &a, "dark", "fr-FR");
        assert!(p.contains("<td>Bread</td>") && p.contains("class=\"dark\""));
        assert!(p.contains(manifest::localized(&app().name, "fr")));
        assert!(p.contains("Add &lt;b&gt;bread") && !p.contains("<script"));
        assert!(page(&app(), &a, "light", "ar").contains("dir=\"rtl\""));
    }

    #[test]
    fn a_page_is_drawn_and_nothing_of_it_runs() {
        let charts = [("aGVsbG8=".to_owned(), "Sales \"2027\"".to_owned())];
        let p = of_page(
            &app(),
            "# Orders\n\n<script>alert(1)</script>",
            &charts,
            "light",
            "ar",
        );
        assert!(p.contains("<h1>Orders</h1>") && !p.contains("<script"));
        assert!(p.contains("data:image/png;base64,aGVsbG8=") && p.contains("Sales &quot;2027&quot;"));
        assert!(p.contains("dir=\"rtl\""));
    }

    #[test]
    fn an_answer_names_a_tool_of_the_app() {
        let mut a = answer("Done.");
        a.tool = "fly".into();
        assert!(a.check(&app()).is_err());
        assert!(answer(" ").check(&app()).is_err());
    }
}
