//! The browsers the assistant can have (ADR-0153): `contracts/browser-engines.json`, which the web app and the
//! installer read too.

use std::sync::LazyLock;

use serde::Deserialize;

/// The image of the complete browser; those of the others have its name and their suffix.
pub const IMAGE: &str = "bragnan-sandbox-browser";
/// The choice of whoever chose nothing: it follows the server.
pub const AUTO: &str = "auto";
/// What a choice is worth: [`AUTO`], then every browser of the list.
pub const CHOICES: &[&str] = &[AUTO, "full", "light", "chrome", "text"];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Engine {
    pub id: String,
    /// The program, by its own name.
    pub browser: String,
    /// What the name of its image ends with.
    pub image: String,
    /// It draws pages: they can be watched, photographed, and taken over.
    pub draws: bool,
    /// The memory it took at most on the pages it was measured with.
    pub memory_mb: i64,
    /// What its image takes on the disk.
    pub disk_mb: i64,
    /// The memory of the server from which it is the one recommended; nothing when it never is.
    pub recommended_from_mb: Option<i64>,
    /// Its image is made on the server from the complete one: its license does not let Bragnan give it away.
    pub made_here: bool,
}

#[derive(Deserialize)]
struct Contract {
    engines: Vec<Engine>,
}

static ENGINES: LazyLock<Vec<Engine>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contracts/browser-engines.json"))
        .map(|c| c.engines)
        .unwrap_or_default()
});

pub fn all() -> &'static [Engine] {
    &ENGINES
}

pub fn get(id: &str) -> Option<&'static Engine> {
    ENGINES.iter().find(|e| e.id == id)
}

/// The browser recommended for a server with this much memory.
pub fn recommended(memory_mb: i64) -> Option<&'static Engine> {
    ENGINES
        .iter()
        .filter(|e| e.recommended_from_mb.is_some_and(|from| memory_mb >= from))
        .max_by_key(|e| e.recommended_from_mb)
}

/// The browser a choice stands for on a server with this much memory.
pub fn chosen(choice: &str, memory_mb: i64) -> Option<&'static Engine> {
    get(choice).or_else(|| recommended(memory_mb))
}

/// The image of a browser, beside the one the sandbox was given. `None`: that one is not Bragnan's own, or is
/// named by its content, and it is then the only one there is.
pub fn image(given: &str, engine: &Engine) -> Option<String> {
    let (folder, name) = given.rsplit_once('/').map_or(("", given), |(f, n)| (f, n));
    let (name, tag) = name.split_once(':').map_or((name, None), |(n, t)| (n, Some(t)));
    if name != IMAGE || given.contains('@') {
        return None;
    }
    let mut image = String::new();
    if !folder.is_empty() {
        image.push_str(folder);
        image.push('/');
    }
    image.push_str(IMAGE);
    image.push_str(&engine.image);
    if let Some(tag) = tag {
        image.push(':');
        image.push_str(tag);
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_and_is_what_can_be_chosen() {
        let ids: Vec<&str> = all().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(CHOICES[0], AUTO);
        assert_eq!(CHOICES[1..], ids[..]);
    }

    #[test]
    fn the_browser_follows_the_server_until_one_is_chosen() {
        let on = |mb| recommended(mb).map(|e| e.id.as_str());
        assert_eq!(on(0), Some("light"), "a server that does not say");
        assert_eq!(on(3_900), Some("light"));
        assert_eq!(on(7_800), Some("full"));
        assert_eq!(chosen(AUTO, 3_900).map(|e| e.id.as_str()), Some("light"));
        assert_eq!(chosen("text", 64_000).map(|e| e.id.as_str()), Some("text"));
        // Nobody loses the live view without having chosen it.
        assert!(all().iter().all(|e| e.draws || e.recommended_from_mb.is_none()));
    }

    #[test]
    fn each_browser_has_its_image_beside_the_one_given() {
        let light = get("light").unwrap_or_else(|| panic!("no light browser"));
        let of = |given| image(given, light);
        assert_eq!(
            of("ghcr.io/ndnci/bragnan-sandbox-browser:0.11.0").as_deref(),
            Some("ghcr.io/ndnci/bragnan-sandbox-browser-light:0.11.0")
        );
        assert_eq!(
            of("localhost:5000/bragnan-sandbox-browser").as_deref(),
            Some("localhost:5000/bragnan-sandbox-browser-light")
        );
        assert_eq!(
            of("bragnan-sandbox-browser:dev").as_deref(),
            Some("bragnan-sandbox-browser-light:dev")
        );
        assert_eq!(of("example.org/my-browser:1"), None, "somebody's own");
        assert_eq!(
            of("ghcr.io/ndnci/bragnan-sandbox-browser@sha256:00"),
            None,
            "by its content"
        );
        let full = get("full").unwrap_or_else(|| panic!("no full browser"));
        let given = "ghcr.io/ndnci/bragnan-sandbox-browser:0.11.0";
        assert_eq!(image(given, full).as_deref(), Some(given));
    }
}
