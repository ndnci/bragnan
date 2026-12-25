//! A browser session against the real container engine (ADR-0028): Chromium in the browser
//! image, locked down like a run, reaching a page on this host only through the egress proxy.
//! Needs Docker; builds the browser image when it is missing (a large first download).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::SandboxSession;
use bragnan_sandbox::runner::{Egress, LABEL};
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::testing::{browser_text_image, controller_with, controller_with_image};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PAGE: &str = r#"<!doctype html><html><head><title>Orders</title></head><body>
<h1>Your orders</h1>
<label>Email <input name="email"></label>
<label>Password <input type="password" name="password"></label>
<button onclick="document.querySelector('h1').textContent = 'Signed in as ' + document.querySelector('[name=email]').value">Sign in</button>
<a href="/report.csv">Get the report</a>
<p></p><script>document.querySelector('p').textContent = ['Seen:', navigator.language,
  Intl.DateTimeFormat().resolvedOptions().timeZone, screen.width, /Headless/.test(navigator.userAgent)].join(' ')</script>
</body></html>"#;

/// What Cloudflare answers before it shows a page, and a site that is asked too much.
const CHECKED: &str = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/html\r\ncf-mitigated: challenge\r\nContent-Length: 11\r\nConnection: close\r\n\r\nJust a sec.";
const BUSY: &str = "HTTP/1.1 429 Too Many Requests\r\nContent-Type: text/html\r\nRetry-After: 90\r\nContent-Length: 5\r\nConnection: close\r\n\r\nLater";

/// A small site on this host's loopback: a page and a file to download.
async fn origin() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let response = if path.starts_with("/report.csv") {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"report.csv\"\r\nContent-Length: 8\r\nConnection: close\r\n\r\nid,total".to_owned()
                } else if path == "/checked" {
                    CHECKED.to_owned()
                } else if path == "/busy" {
                    BUSY.to_owned()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                        PAGE.len()
                    )
                };
                let _ = s.write_all(response.as_bytes()).await;
            });
        }
    });
    port
}

/// One at a time: the first checks that closing leaves no container behind, which the browser of another test
/// would contradict.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn call(s: &SandboxSession, id: u64, method: &str, params: Value) -> Value {
    let reply = s
        .exchange(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
            Some(id),
            Duration::from_secs(60),
        )
        .await
        .unwrap();
    assert!(!reply.ended, "{method}: the driver stopped: {}", reply.stderr);
    reply.reply.unwrap()
}

#[tokio::test]
async fn a_browser_session_reads_acts_and_downloads_through_the_proxy() {
    let _one = ONE_AT_A_TIME.lock().await;
    let port = origin().await;
    let rules = bragnan_net::proxy::Rules::parse("", &format!("localhost:{port}")).unwrap();
    let (c, _, docker) = controller_with(
        128,
        Some(Egress {
            rules: Arc::new(rules),
            container: None,
            subnets: Default::default(),
        }),
        true,
    )
    .await;
    assert!(c.health().await.unwrap().browser);

    // A browser session takes no command of its own.
    let bad = SessionRequest {
        command: vec!["sh".into()],
        env: Default::default(),
        network: true,
        allow: None,
        out: None,
        browser: true,
        engine: None,
    };
    assert_eq!(
        c.open_session(&bad).await.err().unwrap().kind,
        ErrorKind::Validation
    );

    let s = c
        .open_session(&SessionRequest {
            command: Vec::new(),
            env: [("BROWSER_LOCALE", "fr"), ("BROWSER_TIMEZONE", "Asia/Tokyo")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into(),
            network: true,
            allow: None,
            out: None,
            browser: true,
            engine: None,
        })
        .await
        .unwrap();
    let base = format!("http://localhost:{port}");
    let opened = call(&s, 1, "open", json!({ "url": format!("{base}/") })).await;
    assert_eq!(opened["result"]["title"], "Orders", "{opened}");
    assert_eq!(opened["result"]["status"], 200);

    let tree = call(&s, 2, "read", json!({ "mode": "aria" })).await;
    let content = tree["result"]["content"].as_str().unwrap();
    assert!(content.contains("heading \"Your orders\""), "{content}");
    assert!(content.contains("button \"Sign in\""), "{content}");
    // An ordinary browser, of the person: their language, their time, a screen of the usual size.
    let about = call(&s, 60, "about", json!({})).await;
    if about["result"]["engine"] == "light" {
        // The one without a window says so, and has the screen of the page.
        assert!(content.contains("Seen: fr Asia/Tokyo 1280 true"), "{content}");
    } else {
        assert!(content.contains("Seen: fr Asia/Tokyo 1920 false"), "{content}");
    }
    assert_eq!(opened["result"]["asks"], Value::Null);

    // Typing and clicking; what a password field holds never comes back.
    call(
        &s,
        3,
        "fill",
        json!({ "role": "textbox", "name": "Email", "value": "ada@example.test" }),
    )
    .await;
    call(
        &s,
        4,
        "fill",
        json!({ "role": "textbox", "name": "Password", "value": "correct-horse-battery" }),
    )
    .await;
    call(&s, 5, "click", json!({ "role": "button", "name": "Sign in" })).await;
    let text = call(&s, 6, "read", json!({ "mode": "text" })).await;
    let text = text["result"]["content"].as_str().unwrap();
    assert!(text.contains("Signed in as ada@example.test"), "{text}");
    let tree = call(&s, 7, "read", json!({})).await.to_string();
    assert!(!tree.contains("correct-horse-battery"), "{tree}");

    // Ambiguous and unknown targets are refused with a reason.
    let missing = call(&s, 8, "click", json!({ "role": "button", "name": "Pay now" })).await;
    assert_eq!(missing["error"]["data"]["reason"], "not_found");

    // A download comes back as data, for the quarantine.
    call(
        &s,
        9,
        "click",
        json!({ "role": "link", "name": "Get the report" }),
    )
    .await;
    let mut file = Value::Null;
    for i in 0..20 {
        let d = call(&s, 10 + i, "downloads", json!({})).await;
        if let Some(first) = d["result"]["downloads"].get(0) {
            file = first.clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(file["name"], "report.csv", "{file}");
    assert_eq!(
        STANDARD.decode(file["data"].as_str().unwrap()).unwrap(),
        b"id,total"
    );

    let shot = call(&s, 40, "screenshot", json!({})).await;
    let png = STANDARD.decode(shot["result"]["data"].as_str().unwrap()).unwrap();
    assert!(png.starts_with(b"\x89PNG"), "not a PNG");

    // Only http(s), and only where the proxy allows.
    let file_url = call(&s, 41, "open", json!({ "url": "file:///etc/passwd" })).await;
    assert_eq!(file_url["error"]["data"]["reason"], "invalid_url");
    let elsewhere = call(&s, 42, "open", json!({ "url": "https://example.com/" })).await;
    assert!(elsewhere.get("error").is_some(), "{elsewhere}");

    s.close().await;

    // An app preview (ADR-0032): offline, its tools answered by sample outputs.
    let offline = c
        .open_session(&SessionRequest {
            command: Vec::new(),
            env: Default::default(),
            network: false,
            allow: None,
            out: None,
            browser: true,
            engine: None,
        })
        .await
        .unwrap();
    let page = r#"<!doctype html><script src="bragnan-app.js"></script><p id="out">waiting</p>
<img src="https://example.com/track.png"><script>
bragnan.ready().then(() => bragnan.call("greet", {})).then((r) => { document.getElementById("out").textContent = r.content; });
</script>"#;
    let rendered = call(
        &offline,
        50,
        "render",
        json!({
            "files": {
                "ui/index.html": STANDARD.encode(page),
                "ui/bragnan-app.js": STANDARD.encode(include_str!("../../../sdk/js/bragnan-app.js")),
            },
            "entry": "ui/index.html",
            "app_id": "org.example.hello",
            "calls": { "greet": "Hello from the sample" },
            "theme": "dark",
            "width": 640,
            "height": 400,
        }),
    )
    .await;
    let png = STANDARD
        .decode(
            rendered["result"]["data"]
                .as_str()
                .unwrap_or_else(|| panic!("{rendered}")),
        )
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(rendered["result"]["text"], "Hello from the sample", "{rendered}");
    let bad = call(&offline, 51, "render", json!({ "files": {}, "entry": "x.html" })).await;
    assert_eq!(bad["error"]["data"]["reason"], "invalid_preview");
    offline.close().await;
    assert!(docker.labeled(LABEL).await.unwrap().is_empty());
    assert!(docker.labeled_networks(LABEL).await.unwrap().is_empty());
}

/// A site that wants a person says so, three times at most; one that is asked too much is left alone.
#[tokio::test]
async fn a_site_that_refuses_is_not_hurried() {
    let _one = ONE_AT_A_TIME.lock().await;
    let port = origin().await;
    let rules = bragnan_net::proxy::Rules::parse("", &format!("localhost:{port}")).unwrap();
    let egress = Egress {
        rules: Arc::new(rules),
        container: None,
        subnets: Default::default(),
    };
    let (c, _, _) = controller_with(128, Some(egress), true).await;
    let s = c
        .open_session(&SessionRequest {
            command: Vec::new(),
            env: Default::default(),
            network: true,
            allow: None,
            out: None,
            browser: true,
            engine: None,
        })
        .await
        .unwrap();
    let at = |path: &str| json!({ "url": format!("http://localhost:{port}{path}") });
    for id in 1..=3 {
        let r = call(&s, id, "open", at("/checked")).await;
        assert_eq!(
            r["result"]["asks"],
            json!({ "by": "cloudflare", "whole": true }),
            "{r}"
        );
    }
    let r = call(&s, 4, "open", at("/checked")).await;
    assert_eq!(r["error"]["data"]["reason"], "asks_person", "{r}");
    // The person took over: what the site asked for is answered, and the assistant may go on.
    call(&s, 5, "input", json!({ "kind": "click", "x": 10, "y": 10 })).await;
    let r = call(&s, 6, "open", at("/busy")).await;
    assert_eq!(
        (&r["result"]["rest"], &r["result"]["asks"]),
        (&json!(90), &Value::Null),
        "{r}"
    );
    let r = call(&s, 7, "open", at("/")).await;
    assert_eq!(r["error"]["data"]["reason"], "too_many_requests", "{r}");
    s.close().await;
}

/// The browser that only reads (ADR-0153): the same driver, the same way out, and it says that it draws nothing.
#[tokio::test]
async fn the_browser_that_only_reads_fills_in_pages_and_has_no_picture() {
    let _one = ONE_AT_A_TIME.lock().await;
    let port = origin().await;
    let rules = bragnan_net::proxy::Rules::parse("", &format!("localhost:{port}")).unwrap();
    let egress = Egress {
        rules: Arc::new(rules),
        container: None,
        subnets: Default::default(),
    };
    let (c, _, docker) = controller_with_image(128, Some(egress), Some(browser_text_image().await)).await;
    let s = c
        .open_session(&SessionRequest {
            command: Vec::new(),
            env: [("BROWSER_LOCALE", "fr-FR"), ("BROWSER_TIMEZONE", "Asia/Tokyo")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into(),
            network: true,
            allow: None,
            out: None,
            browser: true,
            engine: None,
        })
        .await
        .unwrap();
    let about = call(&s, 1, "about", json!({})).await;
    assert_eq!(about["result"]["name"], "Lightpanda", "{about}");
    assert_eq!(about["result"]["time_zone"], "Asia/Tokyo", "{about}");
    assert_ne!(about["result"]["version"], "", "{about}");

    let base = format!("http://localhost:{port}");
    let opened = call(&s, 2, "open", json!({ "url": format!("{base}/") })).await;
    assert_eq!(opened["result"]["title"], "Orders", "{opened}");
    assert_eq!(opened["result"]["draws"], false, "{opened}");
    let email = json!({ "role": "textbox", "name": "Email", "value": "ada@example.test" });
    call(&s, 3, "fill", email).await;
    let clicked = call(&s, 4, "click", json!({ "role": "button", "name": "Sign in" })).await;
    assert_eq!(clicked["error"], Value::Null, "{clicked}");
    let read = call(&s, 5, "read", json!({ "mode": "aria" })).await;
    let content = read["result"]["content"].as_str().unwrap_or_default();
    assert!(content.contains("Signed in as ada@example.test"), "{read}");

    let picture = call(&s, 6, "screenshot", json!({})).await;
    assert_eq!(picture["error"]["data"]["reason"], "no_picture", "{picture}");
    // Anything but the site that is allowed stays out of reach.
    let out = call(&s, 7, "open", json!({ "url": "http://127.0.0.1:1/" })).await;
    assert_ne!(out["result"]["status"], 200, "{out}");
    s.close().await;
    assert!(docker.labeled(LABEL).await.unwrap().is_empty());
}
