//! The name people read for each tool comes from the translation catalogs (`tools.names`): the
//! English one must say what the tool's own title says, for every tool an agent can have.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeMap, path::Path, sync::Arc};

use bragnan_agent::{
    app_build::Builder,
    recordings::{Measured, Sound, Unheard},
    tools::{Registry, app_drafts::AppAuthoring, browser::BrowserAccess},
};
use bragnan_core::redact::Secret;
use bragnan_providers::BoxFuture;

mod common;
use common::env;

/// Nothing is listened to here.
struct Silence;

impl Sound for Silence {
    fn measure<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Measured, Unheard>> {
        Box::pin(async { Err(Unheard::Silent) })
    }
    fn cut<'a>(&'a self, _: &'a Path, _: f64, _: f64) -> BoxFuture<'a, Result<Vec<u8>, Unheard>> {
        Box::pin(async { Err(Unheard::Silent) })
    }
}

/// Every tool there is, whatever an instance has installed.
fn every_tool() -> Registry {
    let dir = std::env::temp_dir();
    let stores = bragnan_files::Stores::new(env(), dir.clone());
    let sandbox =
        bragnan_sandbox::client::SandboxClient::new("http://127.0.0.1:8095", Secret::new("x".repeat(32)))
            .unwrap();
    let drives = Arc::new(bragnan_drives::service::Service {
        env: env(),
        clients: Default::default(),
        apis: Default::default(),
        staging: dir.clone(),
        max_bytes: 1,
    });
    Registry::builtin()
        .with_files(stores.clone(), None)
        .with_file_writing(
            stores.clone(),
            bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
        )
        .with_web(
            &bragnan_core::config::ResearchSourcesConfig {
                web: Some(bragnan_core::config::WebSearchConfig {
                    service: bragnan_core::config::SearchService::Searxng,
                    url: "http://search:8080".into(),
                    api_key: None,
                    away: None,
                    away_at: std::net::Ipv4Addr::LOCALHOST,
                }),
                papers: true,
                ..Default::default()
            },
            bragnan_agent::tools::documents::Documents::listed_only(),
        )
        .with_media(bragnan_agent::tools::media::MediaAccess {
            stores: stores.clone(),
            limits: bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
            mode: bragnan_core::config::Mode::Production,
            reliability: bragnan_agent::reliability::Reliability::NONE,
            first_look: std::time::Duration::ZERO,
        })
        .with_teaching(&bragnan_core::config::TeachingConfig {
            together: None,
            localai: Some(bragnan_core::config::TuningServerConfig {
                url: "http://gpu.home:8080".into(),
                api_key: None,
            }),
        })
        .with_drives(drives, stores.clone())
        .with_computers(&bragnan_agent::tools::computer::ComputerAccess {
            stores: stores.clone(),
            limits: bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
        })
        .with_phone(bragnan_agent::calls::Twilio::from_config(
            Some(&bragnan_core::config::SmsConfig {
                account_sid: String::new(),
                auth_token: bragnan_core::redact::Secret::new(String::new()),
                from: "+15550100".into(),
                api_url: "https://api.twilio.com".into(),
            }),
            "https://bragnan.example",
        ))
        .with_calls(Some(bragnan_agent::tools::meetings::Access {
            client: sandbox.clone(),
            ears: bragnan_agent::recordings::Ears::new(
                Arc::new(Silence),
                bragnan_agent::voice::Means::new(bragnan_core::config::Mode::Production, None),
            ),
        }))
        .with_mail(Default::default())
        .with_old_server(&bragnan_agent::imports::remote::Access {
            stores: stores.clone(),
            env: env(),
            mode: bragnan_core::config::Mode::Production,
            limits: bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
            private_hosts: vec![],
            max_upload: 1,
        })
        .with_calendar(Default::default())
        .with_apis(Arc::default())
        .with_service_events(Default::default())
        .with_mcp_servers(Default::default())
        .with_github(bragnan_github::Settings {
            web_url: String::new(),
            api_url: String::new(),
            public_url: String::new(),
            private_origins: Arc::default(),
        })
        .with_addresses(bragnan_addresses::Addresses {
            relaynest: bragnan_addresses::Relaynest::new(
                "http://relaynest-api:3333",
                "rn_ABCDEFGHIJ_0123456789abcdefghij0123456789ABCDEFGHIJ",
            ),
            dns_json_url: String::new(),
        })
        .with_sandbox(Some(sandbox.clone()))
        .with_workshop(Some(bragnan_agent::tools::workshop::WorkshopAccess {
            client: sandbox.clone(),
            stores: stores.clone(),
            limits: bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
        }))
        .with_browser(Some(BrowserAccess {
            client: sandbox.clone(),
            stores,
            limits: bragnan_files::Limits {
                default_quota: None,
                scanning: false,
            },
        }))
        .with_app_authoring(Some(AppAuthoring {
            builder: Builder {
                sandbox: Some(sandbox),
                runtime: Arc::new(bragnan_apps::runtime::Runtime::new().unwrap()),
            },
            data_dir: dir,
            catalog: Some(bragnan_core::config::RegistrySource {
                url: "https://registry.example/".into(),
                public_key: String::new(),
            }),
            production: true,
        }))
        .with_instance_settings(bragnan_settings::Environment::new(|_| None))
        .with_feature_requests()
        .with_setup(Default::default())
}

#[tokio::test]
async fn the_english_catalog_names_every_tool_as_its_title_does() {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../../packages/i18n/messages/en.json")).unwrap();
    let named: BTreeMap<String, String> =
        serde_json::from_value(catalog["tools"]["names"].clone()).unwrap_or_default();
    let titles: BTreeMap<String, String> = every_tool()
        .defs()
        .map(|d| (d.name.to_owned(), d.title.to_owned()))
        .collect();
    assert_eq!(
        named,
        titles,
        "packages/i18n/messages/*.json, tools.names:\n{}",
        serde_json::to_string_pretty(&titles).unwrap()
    );
}

#[test]
fn the_shipped_skills_name_tools_that_exist_and_have_their_texts() {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../../packages/i18n/messages/en.json")).unwrap();
    let texts = catalog["skills"]["shipped"].as_object().unwrap();
    let registry = every_tool();
    let tools: Vec<&str> = registry.defs().map(|d| d.name).collect();
    let shipped = bragnan_agent::shipped_skills::all();
    for (name, s) in shipped {
        for t in &s.draft.tools {
            assert!(tools.contains(&t.as_str()), "{name} names {t}, which no tool has");
        }
        for k in ["title", "description"] {
            assert!(texts[name][k].is_string(), "skills.shipped.{name}.{k} is missing");
        }
    }
    assert_eq!(texts.len(), shipped.len(), "texts of skills that are not shipped");
}

/// Every tool that changes or sends something asks for a capability (ADR-0096), or is listed here
/// with the reason it does not; and what the list of capabilities names exists.
#[tokio::test]
async fn every_tool_that_acts_needs_a_capability() {
    use bragnan_agent::tools::{Effect, needs::needs};
    let registry = every_tool();
    let free: Vec<&str> = registry
        .defs()
        .filter(|d| d.effect != Effect::Read && needs(d.name).is_empty())
        .map(|d| d.name)
        .collect();
    assert_eq!(free, NEEDS_NOTHING);
    let text = include_str!("../src/tools/needs.rs");
    let table = text
        .split("match tool {")
        .nth(1)
        .and_then(|s| s.split("_ => match").next())
        .unwrap();
    for name in table.split('"').skip(1).step_by(2) {
        assert!(
            registry.get(name).is_some(),
            "needs.rs names {name}, which no tool has"
        );
    }
}

/// Their own settings (those of the instance are checked one by one), asking for a feature, proposing a
/// setting (nothing changes before a click, which is checked), the steps and progress of the request, leaving a call,
/// Bragnan's words above the list of the person's own import (ADR-0233), its cards there, which do nothing before the
/// person ticks them (ADR-0239), speaking to the person's
/// other requests, which may do nothing that this one may not (ADR-0173), and commanding a home: who opened it to the person
/// said whether they may, as for what they press there (ADR-0310).
const NEEDS_NOTHING: &[&str] = &[
    "change_instance_setting",
    "change_setting",
    "hand_over",
    "home_command",
    "import_propose",
    "import_say",
    "leave_call",
    "propose_setting",
    "request_feature",
    "share_progress",
    "tell_request",
    "update_plan",
];

/// Every tool that asks each time says what it puts at stake (ADR-0097), or is listed as one a free
/// assistant uses by itself. A new one counts as deleting for good until somebody decides.
#[tokio::test]
async fn what_every_critical_tool_puts_at_stake_was_decided() {
    use bragnan_agent::autonomy::{ASKED_ELSEWHERE, Stake, stake};
    let sorted = [
        ("addresses_remove", Stake::Erase),
        ("browser_handover", Stake::Person),
        ("calendar_delete_event", Stake::Erase),
        ("call_by_phone", Stake::Person),
        ("card_issue", Stake::Pay),
        ("change_instance_setting", Stake::Person),
        ("change_space_people", Stake::Person),
        ("computer_act", Stake::Person),
        ("computer_change", Stake::Person),
        ("computer_code", Stake::Person),
        ("computer_files", Stake::Person),
        ("computer_look", Stake::Person),
        ("computer_run", Stake::Person),
        ("drive_delete", Stake::Erase),
        ("instruct_topic", Stake::Person),
        ("join_call", Stake::Person),
        ("my_browser_act", Stake::Person),
        ("my_browser_read", Stake::Person),
        ("old_server_change", Stake::Person),
        ("request_feature", Stake::Person),
    ];
    use bragnan_agent::tools::Risk;
    let registry = every_tool();
    let mut at_stake: Vec<(&str, Stake)> = registry
        .defs()
        .filter(|d| d.risk == Risk::Critical)
        .filter_map(|d| Some((d.name, stake(d, None)?)))
        .collect();
    at_stake.sort_by_key(|(n, _)| *n);
    assert_eq!(at_stake, sorted);
    for name in ASKED_ELSEWHERE {
        assert!(registry.get(name).is_some(), "no tool is called {name}");
    }
}

/// Activity says what started a request: whatever the database accepts has a name there.
#[tokio::test]
async fn whatever_starts_a_request_has_a_name_in_activity() {
    let db = bragnan_db::testing::fresh_db().await;
    let list: String = bragnan_db::sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname = 'runs_trigger_check'",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    let texts: serde_json::Value =
        serde_json::from_str(include_str!("../../../packages/i18n/messages/en.json")).unwrap();
    let names = &texts["activity"]["trigger"];
    let known: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
    assert!(known.contains(&"user") && known.contains(&"reading"), "{list}");
    for trigger in known {
        assert!(
            names[trigger].is_string(),
            "{trigger} has no name in activity.trigger"
        );
    }
}

#[test]
fn a_search_of_everything_has_tools_that_exist_and_only_read() {
    use bragnan_agent::requests::Finding;
    use bragnan_agent::tools::{Effect, Risk};
    let all = every_tool();
    for finding in [Finding::Requests, Finding::Everywhere] {
        assert_eq!(Finding::of(Some(finding.purpose())), Some(finding));
        for name in finding.tools() {
            let tool = all.get(name).unwrap_or_else(|| panic!("no tool {name}"));
            assert_eq!(
                (tool.def().effect, tool.def().risk),
                (Effect::Read, Risk::Low),
                "{name}"
            );
        }
    }
    assert_eq!(Finding::of(None), None);
}
