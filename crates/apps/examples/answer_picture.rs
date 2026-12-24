//! Writes the pages of the pictures of an app without an interface, to take them with a browser. Two
//! arguments: the folder of the app, with its `preview.json`, and the folder of the pages. A draft
//! gets its pictures by itself, from the sandbox's browser.

use std::path::Path;

use bragnan_apps::{answer_picture, drafts, manifest::Manifest};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(app), Some(out)) = (args.next(), args.next()) else {
        return Err("usage: answer_picture <folder of the app> <folder of the pages>".into());
    };
    let read = |name: &str| std::fs::read_to_string(Path::new(&app).join(name));
    let manifest = Manifest::parse(read("manifest.json")?.as_bytes())?;
    std::fs::create_dir_all(&out)?;
    if let Some(icon) = &manifest.icon {
        std::fs::copy(Path::new(&app).join(icon), Path::new(&out).join(icon))?;
    }
    for s in drafts::read_screens(&read(drafts::PREVIEW)?, Some(&manifest))? {
        if let Some(a) = &s.answer {
            let page = answer_picture::page(&manifest, a, &s.theme, &s.locale);
            std::fs::write(Path::new(&out).join(format!("{}.html", s.name)), page)?;
            println!("{}.html {}x{}", s.name, s.width, s.height);
        }
    }
    Ok(())
}
