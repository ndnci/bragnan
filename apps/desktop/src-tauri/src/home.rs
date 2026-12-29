//! What the app's own page can ask: connecting this computer (ADR-0143), and its options. No other page has
//! these commands.

use bragnan_paired::http::Client;
use bragnan_paired::pair::{self, Discovery, Kind, Link};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager as _, Url};
use tauri_plugin_autostart::ManagerExt as _;

use crate::desk::{Asked, DESKTOP, Desk, Options, ShortcutState, held};
use crate::here::{self, Here};
use crate::leave::{self, Way};
use crate::shortcut::What;
use crate::texts::TEXTS;
use crate::{notes, shortcut, tray, typing, window};

/// A code of `errors` in the page's texts.
pub type Trouble = &'static str;

pub fn code_of(e: &anyhow::Error) -> Trouble {
    match pair::kind_of(e) {
        Some(Kind::Address) => "address",
        Some(Kind::Insecure) => "insecure",
        Some(Kind::Unreachable) => "unreachable",
        Some(Kind::NotBragnan) => "not_bragnan",
        Some(Kind::Impostor) => "impostor",
        Some(Kind::Code) => "code",
        Some(Kind::TooMany) => "too_many",
        Some(Kind::OtherKind) => "other_kind",
        None => "unknown",
    }
}

#[derive(Serialize)]
pub struct Look {
    locale: &'static str,
    texts: &'static Value,
    version: &'static str,
    /// Bragnan itself, when it is on this computer or can be put there.
    here: here::Look,
    /// The Bragnan of this computer is there, and not among the instances.
    apart: bool,
    newer: Option<String>,
    instances: Vec<Instance>,
    waiting: Option<Waiting>,
    offered: Option<Offered>,
    /// The instance just connected, until its person said whether it may work on this computer.
    fresh: Option<String>,
    /// The instance whose rights were asked for by the menu of the icon: said once.
    rights_of: Option<String>,
    /// A terminal asked to uninstall the app: said once.
    leaving: bool,
    /// How the app would leave this computer.
    leaves: Way,
    trouble: Option<Trouble>,
    /// The address to connect again.
    closed: Option<String>,
    options: Options,
    autostart: bool,
    /// To talk, to dictate and to ask about what is selected.
    keys: [Keys; 3],
    /// Whether this system lets the app type in another program, and read what is selected there.
    types: bool,
}

#[derive(Serialize)]
struct Keys {
    /// Those that can be chosen.
    all: &'static [&'static str],
    state: ShortcutState,
}

#[derive(Serialize)]
struct Instance {
    id: String,
    host: String,
    /// The one of this computer.
    own: bool,
}

/// The browser is open on this one.
#[derive(Serialize)]
struct Waiting {
    host: String,
    address: String,
    page: String,
}

/// A link that nobody here asked for.
#[derive(Serialize)]
struct Offered {
    host: String,
    fingerprint: Option<String>,
}

#[tauri::command]
pub fn look(app: AppHandle) -> Look {
    let desk = app.state::<Desk>();
    let sessions = desk.sessions();
    Look {
        locale: TEXTS.locale,
        texts: &TEXTS.all,
        version: env!("CARGO_PKG_VERSION"),
        here: app.state::<Here>().look(),
        apart: here::apart(&app),
        newer: held(&desk.newer).clone(),
        instances: sessions
            .into_iter()
            .map(|s| Instance {
                host: here::name(&app, &s.url),
                own: here::own(&app, &s.url),
                id: s.instance_id,
            })
            .collect(),
        waiting: held(&desk.asked).as_ref().map(|a| Waiting {
            host: here::name(&app, &a.url),
            address: a.url.clone(),
            page: a.page.clone(),
        }),
        offered: held(&desk.offered).as_ref().map(|l| Offered {
            host: here::name(&app, &l.url),
            fingerprint: l.fingerprint.clone(),
        }),
        fresh: held(&desk.fresh).clone(),
        rights_of: held(&desk.rights_of).take(),
        leaving: std::mem::take(&mut *held(&desk.leaving)),
        leaves: leave::way(),
        trouble: *held(&desk.trouble),
        closed: held(&desk.closed).clone(),
        options: desk.options(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        keys: {
            let states = *held(&desk.shortcuts);
            What::ALL.map(|what| Keys {
                all: what.keys(),
                state: states[what as usize],
            })
        },
        types: typing::possible(),
    }
}

/// The name this computer has for its person.
pub fn computer_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    match name.trim_end_matches(".local").trim() {
        "" => "Computer".to_owned(),
        name => name.chars().take(80).collect(),
    }
}

/// The page of the instance that connects this computer.
fn page(url: &str, challenge: &str) -> anyhow::Result<Url> {
    Ok(Url::parse_with_params(
        &format!("{url}/connect"),
        &[("challenge", challenge), ("name", &computer_name())],
    )?)
}

/// Checks the instance, then opens the person's browser on it. A link to pair, pasted in the place of the address,
/// does what it does when it is opened: it asks.
#[tauri::command]
pub async fn connect(app: AppHandle, address: String) -> Result<(), Trouble> {
    if let Some(link) = pair::read_link(&address) {
        linked(&app, link).await;
        return Ok(());
    }
    let desk = app.state::<Desk>();
    *held(&desk.trouble) = None;
    *held(&desk.closed) = None;
    let asked = async {
        let url = pair::address(&address)?;
        let who = pair::inspect(&desk.http, &url, None).await?;
        let (verifier, challenge) = pair::secret()?;
        let page = page(&url, &challenge)?.into();
        Ok(Asked {
            url,
            who,
            verifier,
            page,
        })
    }
    .await
    .map_err(|e| code_of(&e))?;
    let page = asked.page.clone();
    *held(&desk.offered) = None;
    *held(&desk.asked) = Some(asked);
    window::changed(&app);
    open::that_detached(page).map_err(|_| "browser")
}

/// The code typed by hand, from the page the browser shows.
#[tauri::command]
pub async fn use_code(app: AppHandle, code: String) -> Result<(), Trouble> {
    let asked = held(&app.state::<Desk>().asked).clone().ok_or("unknown")?;
    finish(&app, asked, &code).await
}

/// A link of the kind `bragnan://pair`. The one the app asked for connects; any other waits for the person.
pub async fn linked(app: &AppHandle, link: Link) {
    let desk = app.state::<Desk>();
    let asked = held(&desk.asked)
        .clone()
        .filter(|a| link.fingerprint.as_deref() == Some(a.who.fingerprint.as_str()));
    match asked {
        Some(asked) => {
            if let Err(code) = finish(app, asked, &link.code).await {
                window::trouble(app, code);
            }
        }
        None => {
            *held(&desk.trouble) = None;
            *held(&desk.offered) = Some(link);
            window::home(app).ok();
            window::changed(app);
        }
    }
}

/// The person accepts a link that the app had not asked for.
#[tauri::command]
pub async fn accept(app: AppHandle) -> Result<(), Trouble> {
    let desk = app.state::<Desk>();
    let link = held(&desk.offered).clone().ok_or("unknown")?;
    let (url, who) = async {
        let url = pair::address(&link.url)?;
        let who = pair::inspect(&desk.http, &url, link.fingerprint.as_deref()).await?;
        Ok((url, who))
    }
    .await
    .map_err(|e| code_of(&e))?;
    paired(&app, &url, &who, &link.code, None).await
}

async fn finish(app: &AppHandle, asked: Asked, code: &str) -> Result<(), Trouble> {
    paired(app, &asked.url, &asked.who, code, Some(&asked.verifier)).await
}

/// Trades the code for the session of this computer, then asks whether the instance may also work on it. The
/// answer opens the instance: [`open`], or the page of what is allowed.
async fn paired(
    app: &AppHandle,
    url: &str,
    who: &Discovery,
    code: &str,
    verifier: Option<&str>,
) -> Result<(), Trouble> {
    let desk = app.state::<Desk>();
    let id = who.instance_id.clone();
    let connected = async {
        let store = desk.store(&id)?;
        let session = pair::redeem(&desk.http, url, code, verifier, &computer_name(), who, &DESKTOP).await?;
        // The session it had is not left open behind.
        if let Ok(mut old) = Client::open(store.clone()) {
            old.post("/api/v1/auth/logout", &Value::Null).await.ok();
            if let Some(window) = window::of_instance(app, &id) {
                window.destroy().ok();
            }
        }
        crate::work::renewed(app, &id);
        store.save(&session)
    }
    .await;
    connected.map_err(|e| code_of(&e))?;
    *held(&desk.asked) = None;
    *held(&desk.offered) = None;
    *held(&desk.trouble) = None;
    *held(&desk.fresh) = Some(id.clone());
    tray::refresh(app);
    notes::watch(app, &id);
    window::home(app).map_err(|_| "unknown")
}

#[tauri::command]
pub fn cancel(app: AppHandle) {
    let desk = app.state::<Desk>();
    *held(&desk.asked) = None;
    *held(&desk.offered) = None;
    *held(&desk.trouble) = None;
    window::changed(&app);
}

#[tauri::command]
pub async fn open(app: AppHandle, id: String) -> Result<(), Trouble> {
    window::open(&app, &id, None).await.map_err(|_| "unreachable")
}

/// Opens the page of the guide with the files of the latest version, for whom `update_now` does not work.
#[tauri::command]
pub fn update() -> Result<(), Trouble> {
    let docs = option_env!("BRAGNAN_DOCS_URL").unwrap_or("https://docs.bragnan.com");
    open::that_detached(format!("{docs}/guide/desktop#install-it")).map_err(|_| "unknown")
}

/// Disconnects this computer: its session ends on the instance too, when it answers.
#[tauri::command]
pub async fn forget(app: AppHandle, id: String) {
    if let Ok(mut client) = app.state::<Desk>().store(&id).and_then(Client::open) {
        client.post("/api/v1/auth/logout", &Value::Null).await.ok();
    }
    window::leave(&app, &id);
}

/// One of the options of this computer.
#[tauri::command]
pub fn set_option(app: AppHandle, name: String, value: Value) -> Result<(), Trouble> {
    let desk = app.state::<Desk>();
    let on = value.as_bool();
    let changed = match (name.as_str(), on) {
        ("notifications", Some(on)) => desk.change(|o| o.notifications = on),
        ("keep", Some(on)) => desk.change(|o| o.keep = on),
        ("autostart", Some(true)) => app.autolaunch().enable().map_err(Into::into),
        ("autostart", Some(false)) => app.autolaunch().disable().map_err(Into::into),
        ("shortcut" | "dictation" | "ask", _) => {
            let what = match name.as_str() {
                "shortcut" => What::Talk,
                "dictation" => What::Dictate,
                _ => What::Ask,
            };
            let keys = value
                .as_str()
                .filter(|k| what.keys().contains(k))
                .map(str::to_owned);
            let done = desk.change(|o| match what {
                What::Talk => o.shortcut = keys,
                What::Dictate => o.dictation = keys,
                What::Ask => o.ask = keys,
            });
            shortcut::apply(&app);
            done
        }
        _ => return Err("unknown"),
    };
    window::changed(&app);
    changed.map_err(|_| "unknown")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_opens_the_page_that_connects() {
        let page = page("https://bragnan.example", "abc-_").unwrap();
        assert_eq!(page.path(), "/connect");
        let asked: Vec<(String, String)> = page.query_pairs().into_owned().collect();
        assert_eq!(asked[0], ("challenge".to_owned(), "abc-_".to_owned()));
        assert_eq!(asked[1].0, "name");
        assert!(!asked[1].1.is_empty());
    }

    #[test]
    fn each_trouble_has_its_text() {
        let texts: Value =
            serde_json::from_str(include_str!("../../../../packages/i18n/messages/desktop/en.json")).unwrap();
        for bad in ["", "http://bragnan.example.org"] {
            let code = code_of(&pair::address(bad).unwrap_err());
            assert!(texts["errors"][code].is_string(), "{code}");
        }
        for code in [
            "unreachable",
            "not_bragnan",
            "impostor",
            "code",
            "too_many",
            "other_kind",
            "browser",
            "signed_out",
            "unknown",
        ] {
            assert!(texts["errors"][code].is_string(), "{code}");
        }
    }
}
