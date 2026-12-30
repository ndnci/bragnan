#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::collections::HashMap;

fn env(extra: &[(&str, &str)]) -> Environment {
    let mut vars: HashMap<String, String> = [
        ("BRAGNAN_PUBLIC_URL", "https://bragnan.example.org"),
        ("DATABASE_URL", "postgres://x:y@localhost/z"),
    ]
    .iter()
    .chain(extra)
    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
    .collect();
    vars.insert("BRAGNAN_MODE".into(), "production".into());
    Environment::new(move |k| vars.get(k).cloned())
}

fn typed(of: &[(&str, &str)]) -> HashMap<String, Option<String>> {
    of.iter()
        .map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned())))
        .collect()
}

fn saved(id: &str, of: &[(&str, &str)]) -> Stored {
    let unit = catalog::unit(id).unwrap();
    let values = read(&env(&[]), unit, &typed(of), &Stored::default()).unwrap();
    Stored::default().with(unit, Some(values))
}

fn code(e: Error) -> (String, String) {
    (e.fields[0].field.clone(), e.fields[0].code.clone())
}

#[test]
fn a_saved_setting_is_read_like_a_variable() {
    let stored = saved("trash", &[("value", "7")]);
    assert_eq!(env(&[]).config(&stored).unwrap().files.trash_days, 7);
    let google = saved("google", &[("client_id", "id"), ("client_secret", "s3cret")]);
    let cfg = env(&[]).config(&google).unwrap();
    assert_eq!(cfg.oauth_google.unwrap().client_secret.expose(), "s3cret");
}

#[test]
fn administrators_can_make_an_arrangement_of_their_own() {
    let stored = saved("home_layout", &[("value", "made:list=left,flow=thread")]);
    let kept = env(&[]).config(&stored).unwrap().home_layout;
    assert!(
        kept.starts_with("made:flow=thread,list=left,sphere=above"),
        "{kept}"
    );
    let unit = catalog::unit("home_layout").unwrap();
    for wrong in ["made:list=nowhere", "own:1", "instance"] {
        assert!(read(&env(&[]), unit, &typed(&[("value", wrong)]), &Stored::default()).is_err());
    }
}

/// The compose files pass every variable, empty when nobody set it.
#[test]
fn an_empty_variable_is_one_that_is_not_set() {
    let names = UNITS
        .iter()
        .flat_map(|u| u.fields)
        .flat_map(|f| [Some(f.variable), f.file])
        .flatten();
    let empty: Vec<(&str, &str)> = names.map(|n| (n, "")).collect();
    let none = Stored::default();
    assert_eq!(
        format!("{:?}", env(&empty).config(&none).unwrap()),
        format!("{:?}", env(&[]).config(&none).unwrap()),
    );
    for unit in UNITS {
        assert_eq!(env(&empty).source(unit, &none), Source::Default, "{}", unit.id);
    }
}

#[test]
fn the_environment_wins_and_its_defaults_do_not_count() {
    let stored = saved("trash", &[("value", "7")]);
    let trash = catalog::unit("trash").unwrap();
    let set = env(&[("BRAGNAN_TRASH_DAYS", "90")]);
    assert_eq!(set.config(&stored).unwrap().files.trash_days, 90);
    assert_eq!(set.source(trash, &stored), Source::Environment);
    // What the compose files used to pass for everyone.
    for same in ["30", "", " "] {
        let default = env(&[("BRAGNAN_TRASH_DAYS", same)]);
        assert_eq!(default.source(trash, &stored), Source::App);
        assert_eq!(default.config(&stored).unwrap().files.trash_days, 7);
    }
    assert_eq!(env(&[]).source(trash, &Stored::default()), Source::Default);
}

#[test]
fn a_service_is_set_in_one_place_only() {
    // A secret file in the environment locks the whole service: no half from each side.
    let stored = saved("google", &[("client_id", "app"), ("client_secret", "app")]);
    let google = catalog::unit("google").unwrap();
    let set = env(&[
        ("BRAGNAN_OAUTH_GOOGLE_CLIENT_ID", "env"),
        ("BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET", "env"),
    ]);
    assert_eq!(set.source(google, &stored), Source::Environment);
    let app = set.config(&stored).unwrap().oauth_google.unwrap();
    assert_eq!(
        (app.client_id.as_str(), app.client_secret.expose().as_str()),
        ("env", "env")
    );
    let file = env(&[("BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE", "/run/secret")]);
    assert_eq!(file.sets(google), ["BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE"]);
}

#[test]
fn a_hosted_instance_keeps_what_is_the_hosts() {
    let hosted = env(&[("BRAGNAN_BACKUPS_BY_HOST", "true")]);
    for group in Group::ALL {
        assert_eq!(hosted.locks(group), group.of_the_host());
        assert!(!env(&[]).locks(group));
    }
    let stored = saved("private_mcp", &[("value", "http://10.0.0.5:8080")]);
    assert!(hosted.config(&stored).unwrap().mcp_private.is_empty());
    assert_eq!(env(&[]).config(&stored).unwrap().mcp_private.len(), 1);
}

#[test]
fn what_is_not_valid_is_refused_and_never_stops_a_start() {
    let stored = saved("private_mail", &[("value", "nowhere")]);
    let e = env(&[]).config(&stored).unwrap_err();
    assert_eq!(variable_of(&e), "BRAGNAN_MAIL_PRIVATE_HOSTS");
    let cfg = env(&[]).config_that_starts(&stored).unwrap();
    assert!(cfg.mail_private_hosts.is_empty());
    // A mistake in the environment still stops it, and says which.
    let broken = env(&[("BRAGNAN_MAIL_PRIVATE_HOSTS", "nowhere")]);
    assert!(broken.config_that_starts(&Stored::default()).is_err());
}

#[test]
fn what_is_typed_is_checked() {
    let of = |id: &str, t: &[(&str, &str)]| {
        read(
            &env(&[]),
            catalog::unit(id).unwrap(),
            &typed(t),
            &Stored::default(),
        )
    };
    assert_eq!(
        code(of("trash", &[("value", "0")]).unwrap_err()).1,
        "out_of_range"
    );
    assert_eq!(
        code(of("trash", &[("value", "a week")]).unwrap_err()).1,
        "invalid"
    );
    assert_eq!(
        of("storage_quota", &[("value", "0")]).unwrap()["value"].as_str(),
        "0"
    );
    assert_eq!(
        code(of("google", &[("client_id", "id")]).unwrap_err()),
        ("client_secret".into(), "required".into())
    );
    assert_eq!(code(of("google", &[("other", "x")]).unwrap_err()).1, "unknown");
    assert_eq!(
        code(of("update_channel", &[("value", "nightly")]).unwrap_err()).1,
        "invalid"
    );
    assert_eq!(
        code(of("private_ssh", &[("value", "a b:22")]).unwrap_err()).1,
        "invalid"
    );
    // One per line or separated by commas, once each.
    let hosts = of("private_ssh", &[("value", "a:22\n b:22,\na:22")]).unwrap();
    assert_eq!(hosts["value"].as_str(), "a:22,b:22");
    // The default is not worth keeping.
    assert!(of("trash", &[("value", "30")]).unwrap().is_empty());
}

#[test]
fn a_secret_is_kept_for_the_same_service_only() {
    let oidc = catalog::unit("oidc").unwrap();
    let first = [
        ("issuer", "https://id.example.org"),
        ("client_id", "bragnan"),
        ("client_secret", "s3cret"),
    ];
    let stored = saved("oidc", &first);
    let kept = read(&env(&[]), oidc, &typed(&first[..2]), &stored).unwrap();
    assert_eq!(kept["client_secret"].as_str(), "s3cret");
    let moved = [("issuer", "https://elsewhere.example.org"), first[1]];
    assert!(
        !read(&env(&[]), oidc, &typed(&moved), &stored)
            .unwrap()
            .contains_key("client_secret")
    );
    let removed = [first[0], first[1], ("client_secret", "")];
    assert!(
        !read(&env(&[]), oidc, &typed(&removed), &stored)
            .unwrap()
            .contains_key("client_secret")
    );
}

#[test]
fn every_setting_has_its_words_in_every_language() {
    use crate::texts;
    for u in UNITS {
        assert!(!texts::about(u).is_empty(), "{}", u.id);
        for locale in bragnan_core::locale::codes() {
            // The one service whose name is written like its id.
            assert!(
                u.id == "ntfy" || texts::name(locale, u) != u.id,
                "{} in {locale}",
                u.id
            );
        }
        for f in u.fields.iter().filter(|_| u.from_chat()) {
            if let Kind::Choice(of) = f.kind {
                for v in of {
                    assert_ne!(texts::value("en", u, f, v), **v, "{}.{} {v}", u.id, f.name);
                }
            }
        }
    }
}

#[test]
fn the_search_of_this_server_is_a_start_not_a_lock() {
    let unit = catalog::unit("web_search").unwrap();
    // As the installer leaves it, and as it is when nothing names a service.
    for extra in [
        &[
            ("BRAGNAN_SEARCH_URL", "http://search:8080"),
            ("BRAGNAN_WEB_SEARCH", "searxng"),
        ][..],
        &[("BRAGNAN_SEARCH_URL", "http://search:8080")][..],
    ] {
        let env = env(extra);
        let none = Stored::default();
        env.editable(unit).unwrap();
        assert_eq!(env.source(unit, &none), Source::Default);
        assert_eq!(
            env.value(unit, &unit.fields[0], &none).as_deref(),
            Some("searxng")
        );
        assert!(env.config(&none).unwrap().research_sources.web.is_some());
        // Turned off in the app, it stays off.
        let off = read(&env, unit, &typed(&[("service", "off")]), &none).unwrap();
        let off = none.with(unit, Some(off));
        assert_eq!(env.source(unit, &off), Source::App);
        assert!(env.checked(&off, unit).unwrap().research_sources.web.is_none());
    }
    // Another service chosen by whoever runs the server is theirs to change.
    let set = env(&[
        ("BRAGNAN_SEARCH_URL", "http://search:8080"),
        ("BRAGNAN_WEB_SEARCH", "brave"),
    ]);
    assert!(set.editable(unit).is_err());
}

#[test]
fn a_search_service_asks_for_what_it_needs_and_nothing_else() {
    let unit = catalog::unit("web_search").unwrap();
    let env = env(&[]);
    let none = Stored::default();
    let choose = |of: &[(&str, &str)], stored: &Stored| read(&env, unit, &typed(of), stored);
    assert_eq!(
        code(choose(&[("service", "brave")], &none).unwrap_err()),
        ("api_key".into(), "required".into())
    );
    let brave = choose(
        &[
            ("service", "brave"),
            ("api_key", "k"),
            ("searxng_url", "https://searx.example.org"),
        ],
        &none,
    )
    .unwrap();
    assert!(!brave.contains_key("searxng_url"));
    let brave = none.with(unit, Some(brave));
    // The key of Brave neither goes to another service nor stays behind.
    assert!(choose(&[("service", "exa")], &brave).is_err());
    let own = choose(&[("service", "searxng")], &brave).unwrap();
    assert!(!own.contains_key("api_key"));
    // No SearXNG here: its address is needed.
    let own = none.with(unit, Some(own));
    assert_eq!(
        code(env.checked(&own, unit).unwrap_err()),
        ("searxng_url".into(), "required".into())
    );
}
