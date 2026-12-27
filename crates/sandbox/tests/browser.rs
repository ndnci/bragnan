//! A browser session against the real container engine (ADR-0028): Chromium in the browser
//! image, locked down like a run, reaching a page on this host only through the egress proxy.
//! Needs Docker; builds the browser image when it is missing (a large first download).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::{SandboxClient, SandboxSession};
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::runner::{Egress, LABEL};
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::testing::{
    browser_image, browser_text_image, controller_with, controller_with_browsers, controller_with_image,
    ensure_browser_image,
};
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
    reads_acts_and_downloads(false).await;
}

/// Driven without the marks of a program (ADR-0155), it does all the same things.
#[tokio::test]
async fn a_browser_that_hides_that_it_is_driven_does_all_the_same() {
    reads_acts_and_downloads(true).await;
}

async fn reads_acts_and_downloads(camouflage: bool) {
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
    let c = c.with_camouflage(camouflage);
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
        own: None,
        call: false,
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
            own: None,
            call: false,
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
        assert_eq!(about["result"]["automated"], !camouflage, "{about}");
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
            own: None,
            call: false,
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
            own: None,
            call: false,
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
            own: None,
            call: false,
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

/// A computer elsewhere: a browser that lets itself be driven, a site beside it, and what stands for the tunnel to
/// that browser, which only listens to its own computer. Its network has addresses of the internet's kind.
/// The site has no HTTPS, which a complete Chrome refuses in a private window unless it is told not to.
const ELSEWHERE: &str = r#"
B=$(find /opt/browsers -type f \( -name chrome -o -name chrome-headless-shell -o -name headless_shell \) | head -1)
"$B" --headless=new --no-sandbox --remote-debugging-port=9333 --user-data-dir=/tmp/p --disable-features=HttpsFirstBalancedModeAutoEnable \
  "--host-resolver-rules=MAP shop.example.org 203.0.113.10, MAP trap.example.org 127.0.0.1" about:blank &
exec node -e '
const net = require("net"), http = require("http");
net.createServer((c) => { const u = net.connect(9333, "127.0.0.1"); c.pipe(u); u.pipe(c); c.on("error", () => u.destroy()); u.on("error", () => c.destroy()); }).listen(9222);
http.createServer((q, r) => {
  if (q.url === "/file") return r.writeHead(200, { "content-disposition": "attachment; filename=a.txt" }).end("hello");
  if (q.url === "/away") return r.writeHead(302, { location: "http://trap.example.org/" }).end();
  r.writeHead(200, { "content-type": "text/html" }).end("<title>Shop</title><h1>Open</h1><a href=/file>File</a><a href=/away>Away</a>");
}).listen(80);'
"#;

/// Starts it; gives its container and its network.
async fn elsewhere(docker: &Docker) -> (String, String) {
    let image = browser_image();
    ensure_browser_image(docker, &image).await;
    let name = format!("bragnan-test-elsewhere-{}", uuid::Uuid::now_v7().simple());
    let network = json!({ "Name": name, "IPAM": { "Config": [{ "Subnet": "203.0.113.0/24" }] } });
    let net = docker
        .call(hyper::Method::POST, "/networks/create", Some(&network))
        .await
        .unwrap();
    let spec = json!({
        "Image": image,
        "Entrypoint": ["sh", "-c", ELSEWHERE],
        "Env": ["HOME=/tmp"],
        "HostConfig": { "NetworkMode": name, "Memory": 1_i64 << 30, "ShmSize": 128 << 20 },
        "NetworkingConfig": { "EndpointsConfig": { (name.clone()): { "IPAMConfig": { "IPv4Address": "203.0.113.10" } } } },
    });
    let id = docker.create(&name, &spec).await.unwrap();
    docker.start(&id).await.unwrap();
    for _ in 0..120 {
        if tokio::net::TcpStream::connect("203.0.113.10:80").await.is_ok() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    (id, net["Id"].as_str().unwrap().to_owned())
}

/// Somebody's own browser (ADR-0154): driven where it is, which is all the driver can reach, and never on the
/// private network it stands in.
#[tokio::test]
async fn ones_own_browser_is_driven_from_here_and_stays_out_of_its_private_network() {
    let _one = ONE_AT_A_TIME.lock().await;
    let egress = Egress {
        rules: Arc::new(bragnan_net::proxy::Rules::parse("*", "").unwrap()),
        container: None,
        subnets: Default::default(),
    };
    let text = browser_text_image().await;
    let browsers = (text.clone(), vec![("own", text)]);
    let (c, _, docker) = controller_with_browsers(128, Some(egress), Some(browsers)).await;
    let c = c.with_engine("own");
    let ask = SessionRequest {
        command: Vec::new(),
        env: Default::default(),
        network: true,
        allow: Some(vec!["*.example.org".into()]),
        out: None,
        browser: true,
        engine: None,
        own: None,
        call: false,
    };
    let e = c.open_session(&ask).await.err().unwrap();
    assert_eq!(e.kind, ErrorKind::Validation, "{e:?}");

    let (there, net) = elsewhere(&docker).await;
    // Apart, so that what stands for that computer goes away when something here fails too.
    let done = tokio::spawn(driven_there(c, ask)).await;
    docker.remove(&there).await.unwrap();
    docker.remove_network(&net).await.unwrap();
    done.unwrap();
}

async fn driven_there(c: SandboxClient, ask: SessionRequest) {
    let at = |a: &str| {
        c.clone()
            .with_own_browser(Some(bragnan_core::redact::Secret::new(a.to_owned())))
    };
    let s = at("http://203.0.113.10:9222").open_session(&ask).await.unwrap();
    let r = call(&s, 1, "about", json!({})).await;
    assert_eq!(
        (&r["result"]["engine"], &r["result"]["draws"]),
        (&json!("own"), &json!(true)),
        "{r}"
    );
    let r = call(&s, 2, "open", json!({ "url": "http://shop.example.org/" })).await;
    assert_eq!(r["result"]["title"], "Shop", "{r}");
    let r = call(&s, 3, "screenshot", json!({})).await;
    assert_eq!(r["result"]["type"], "image/png", "{}", r["error"]);

    // Its files stay where it is.
    call(&s, 4, "click", json!({ "role": "link", "name": "File" })).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let r = call(&s, 5, "downloads", json!({})).await;
    assert_eq!(r["result"]["downloads"][0]["refused"], "own_browser", "{r}");

    // Its own network, by its address or behind a public name, and the sites nobody allowed.
    for (id, url, why) in [
        (10, "http://127.0.0.1:9333/json/version", "private_network"),
        (11, "http://192.168.1.1/", "private_network"),
        (12, "http://router.local/", "private_network"),
        (13, "http://trap.example.org/", "private_network"),
        (14, "http://shop.example.org/away", "private_network"),
        (15, "https://example.com/", "site_not_allowed"),
    ] {
        let r = call(&s, id, "open", json!({ "url": url })).await;
        assert_eq!(r["error"]["data"]["reason"], why, "{url}: {r}");
    }
    let r = call(&s, 20, "open", json!({ "url": "http://shop.example.org/" })).await;
    assert_eq!(r["result"]["title"], "Shop", "{r}");
    s.close().await;

    // Nothing that can be driven there: it is said, and the driver does not stop.
    let s = at("http://203.0.113.10:80").open_session(&ask).await.unwrap();
    for id in [1, 2] {
        let r = call(&s, id, "open", json!({ "url": "http://shop.example.org/" })).await;
        assert_eq!(r["error"]["data"]["reason"], "own_browser", "{r}");
    }
    s.close().await;
}
