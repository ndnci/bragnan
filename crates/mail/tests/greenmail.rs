//! Email against a real IMAP and SMTP server: the GreenMail container of the development stack
//! (`make up`). Each test creates its own mailboxes through GreenMail's API.

// Sample text with accents, on purpose. cspell:ignore pâss wörd Ordre

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_mail::compose::{self, Outgoing};
use bragnan_mail::imap::{self, Query, Session};
use bragnan_mail::{Credentials, Security, Server, Settings, accounts, inbound, smtp};
use uuid::Uuid;
use zeroize::Zeroizing;

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(default)
}

struct Mail {
    imap: Server,
    smtp: Server,
    settings: Settings,
}

fn mail() -> Mail {
    let (i, s) = (
        port("BRAGNAN_TEST_IMAP_PORT", 53143),
        port("BRAGNAN_TEST_SMTP_PORT", 53025),
    );
    Mail {
        imap: Server {
            host: "127.0.0.1".into(),
            port: i,
            security: Security::None,
        },
        smtp: Server {
            host: "127.0.0.1".into(),
            port: s,
            security: Security::None,
        },
        settings: Settings {
            private_hosts: vec![format!("127.0.0.1:{i}"), format!("127.0.0.1:{s}")],
            ..Default::default()
        },
    }
}

/// A new mailbox; returns its address and password.
async fn mailbox(name: &str) -> (String, String) {
    let address = format!("{name}-{}@example.test", Uuid::now_v7().simple());
    let password = format!("pw-{}", Uuid::now_v7().simple());
    let api = port("BRAGNAN_TEST_MAIL_API_PORT", 53080);
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{api}/api/user"))
        .json(&serde_json::json!({ "email": address, "login": address, "password": password }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("the test mail server is not running (make up): {e}"));
    assert!(res.status().is_success(), "{}", res.status());
    (address, password)
}

fn creds(user: &str, password: &str) -> Credentials {
    Credentials {
        username: user.into(),
        password: Zeroizing::new(password.into()),
        xoauth2: false,
    }
}

async fn send(m: &Mail, from: &(String, String), out: Outgoing) {
    let message = compose::build(&from.0, Some("Sender"), &out).unwrap();
    smtp::send(&m.smtp, &creds(&from.0, &from.1), &m.settings, message)
        .await
        .unwrap();
}

/// Sends a raw message as is (to set headers a real receiving server would add).
async fn send_raw(m: &Mail, from: &str, to: &str, raw: String) {
    let envelope =
        lettre::address::Envelope::new(Some(from.parse().unwrap()), vec![to.parse().unwrap()]).unwrap();
    use lettre::AsyncTransport;
    let t = lettre::AsyncSmtpTransport::<lettre::Tokio1Executor>::builder_dangerous("127.0.0.1")
        .port(m.smtp.port)
        .build();
    t.send_raw(&envelope, raw.as_bytes()).await.unwrap();
}

async fn wait_for(
    m: &Mail,
    who: &(String, String),
    q: &Query,
    n: usize,
) -> Vec<bragnan_mail::parse::Summary> {
    for _ in 0..50 {
        let mut s = Session::open(&m.imap, &creds(&who.0, &who.1), &m.settings)
            .await
            .unwrap();
        let found = s.search(q, 50).await.unwrap();
        s.logout().await;
        if found.len() >= n {
            return found;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("messages did not arrive");
}

#[tokio::test]
async fn sign_in_send_search_read_and_keep_a_draft() {
    let m = mail();
    let ada = mailbox("ada").await;
    let bob = mailbox("bob").await;

    let e = imap::test(&m.imap, &creds(&ada.0, "wrong"), &m.settings)
        .await
        .unwrap_err();
    assert_eq!(e.fields[0].code, "auth_failed");
    // Without the administrator's allowance, the local server is refused.
    let e = imap::test(&m.imap, &creds(&ada.0, &ada.1), &Settings::default())
        .await
        .unwrap_err();
    assert_eq!(e.fields[0].code, "tls_required");
    let folders = imap::test(&m.imap, &creds(&ada.0, &ada.1), &m.settings)
        .await
        .unwrap();
    assert!(folders.all.iter().any(|f| f == "INBOX"));
    smtp::test(&m.smtp, &creds(&ada.0, &ada.1), &m.settings)
        .await
        .unwrap();

    send(
        &m,
        &ada,
        Outgoing {
            to: vec![bob.0.clone()],
            subject: "Lunch on Friday".into(),
            body: "Noon at the usual place?".into(),
            ..Default::default()
        },
    )
    .await;
    send(
        &m,
        &ada,
        Outgoing {
            to: vec![bob.0.clone()],
            subject: "Invoice".into(),
            body: "Attached soon.".into(),
            ..Default::default()
        },
    )
    .await;
    let all = wait_for(&m, &bob, &Query::default(), 2).await;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].subject, "Invoice", "newest first");
    let lunch = wait_for(
        &m,
        &bob,
        &Query {
            subject: Some("lunch".into()),
            ..Default::default()
        },
        1,
    )
    .await;
    assert_eq!(lunch.len(), 1);
    assert!(lunch[0].from.contains(&ada.0));
    assert!(!lunch[0].seen);

    let mut s = Session::open(&m.imap, &creds(&bob.0, &bob.1), &m.settings)
        .await
        .unwrap();
    let raw = s.fetch("INBOX", lunch[0].uid).await.unwrap();
    let msg = bragnan_mail::parse::message(&raw).unwrap();
    assert!(msg.text.contains("Noon at the usual place?"));
    // Reading does not mark the message read.
    let again = s.search(&Query::default(), 10).await.unwrap();
    assert!(again.iter().all(|x| !x.seen));

    // A reply kept as a draft.
    let drafts = s.drafts_folder().await.unwrap();
    let reply = compose::build(
        &bob.0,
        None,
        &Outgoing {
            to: vec![ada.0.clone()],
            subject: "Re: Lunch on Friday".into(),
            body: "Yes!".into(),
            in_reply_to: msg.message_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    s.append(&drafts, "(\\Draft \\Seen)", &reply.formatted())
        .await
        .unwrap();
    let kept = s
        .search(
            &Query {
                folder: Some(drafts.clone()),
                ..Default::default()
            },
            10,
        )
        .await
        .unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].subject, "Re: Lunch on Friday");
    s.logout().await;
}

/// Values that cannot go as quoted strings (8-bit text) go as literals: a password, a search
/// value and a folder name; quotes and backslashes are escaped.
#[tokio::test]
async fn literals_and_escapes_reach_the_server_intact() {
    let m = mail();
    let address = format!("lit-{}@example.test", Uuid::now_v7().simple());
    let password = format!("pâss \"wörd\" \\ {}", Uuid::now_v7().simple());
    let api = port("BRAGNAN_TEST_MAIL_API_PORT", 53080);
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{api}/api/user"))
        .json(&serde_json::json!({ "email": address, "login": address, "password": password }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success(), "{}", res.status());
    let me = (address.clone(), password.clone());
    send(
        &m,
        &me,
        Outgoing {
            to: vec![address.clone()],
            subject: "Réunion \"budget\" \\ 2027".into(),
            body: "Ordre du jour.".into(),
            ..Default::default()
        },
    )
    .await;
    let found = wait_for(
        &m,
        &me,
        &Query {
            subject: Some("Réunion".into()),
            ..Default::default()
        },
        1,
    )
    .await;
    assert_eq!(found[0].subject, "Réunion \"budget\" \\ 2027");
    let quoted = wait_for(
        &m,
        &me,
        &Query {
            subject: Some("\"budget\" \\".into()),
            ..Default::default()
        },
        1,
    )
    .await;
    assert_eq!(quoted.len(), 1);

    let mut s = Session::open(&m.imap, &creds(&me.0, &me.1), &m.settings)
        .await
        .unwrap();
    let raw = s.fetch("INBOX", found[0].uid).await.unwrap();
    assert!(String::from_utf8_lossy(&raw).contains("Ordre du jour."));
    // A folder that does not exist is named as such, and a line break in a name is refused.
    let missing = s.fetch("Nowhere \"here\"", 1).await.unwrap_err();
    assert_eq!(missing.fields[0].code, "unknown");
    let injected = s
        .search(
            &Query {
                folder: Some("INBOX\r\nA9 DELETE INBOX".into()),
                ..Default::default()
            },
            5,
        )
        .await
        .unwrap_err();
    assert_eq!(injected.fields[0].code, "unknown");
    // The session still works after the refusals.
    assert_eq!(s.search(&Query::default(), 5).await.unwrap().len(), 1);
    s.logout().await;
}

async fn seed(db: &bragnan_db::Db) -> Scope {
    let (tenant, user) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, 'ada@example.org', 'Ada')",
    )
    .bind(user)
    .bind(tenant)
    .execute(db.system())
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

#[tokio::test]
async fn commands_by_email_need_a_listed_sender_authenticated_by_the_server() {
    let m = mail();
    let db = fresh_db().await;
    let scope = seed(&db).await;
    let env = bragnan_vault::Envelope::new(std::sync::Arc::new(bragnan_vault::Keyring::from_key(
        1, [3u8; 32],
    )));
    let agent = mailbox("agent").await;

    let mut tx = db.scoped(scope).await.unwrap();
    let folders = imap::test(&m.imap, &creds(&agent.0, &agent.1), &m.settings)
        .await
        .unwrap();
    let account = accounts::create(
        &mut tx,
        &env,
        scope,
        accounts::NewAccount {
            label: "Agent mailbox".into(),
            address: agent.0.clone(),
            display_name: None,
            imap: m.imap.clone(),
            smtp: m.smtp.clone(),
            username: agent.0.clone(),
            secret: accounts::NewSecret::Password(Zeroizing::new(agent.1.clone())),
        },
        &folders,
    )
    .await
    .unwrap();
    // Commands need a sender list and the receiving server's name.
    let refused = accounts::update(
        &mut tx,
        &env,
        scope,
        account.id,
        accounts::Update {
            commands_enabled: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert!(refused.is_err());
    accounts::update(
        &mut tx,
        &env,
        scope,
        account.id,
        accounts::Update {
            commands_enabled: Some(true),
            command_senders: Some(vec!["Ada@Example.org".into()]),
            authserv_id: Some(Some("mx.example.test".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM mail_accounts WHERE id = $1")
        .bind(account.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&stored).contains(&agent.1),
        "the password is sealed"
    );

    let date = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc2822)
        .unwrap();
    let message = |n: u32, from: &str, result: &str| {
        format!(
            "Authentication-Results: mx.example.test; dmarc={result} header.from={}\r\nFrom: Ada <{from}>\r\n\
             To: {}\r\nSubject: Command {n}\r\nMessage-ID: <cmd{n}-{}@example.org>\r\nDate: {date}\r\n\r\n\
             Add milk to my shopping list.\r\n",
            from.rsplit_once('@').unwrap().1,
            agent.0,
            account.id,
        )
    };
    send_raw(
        &m,
        "ada@example.org",
        &agent.0,
        message(1, "ada@example.org", "pass"),
    )
    .await;
    send_raw(
        &m,
        "ada@example.org",
        &agent.0,
        message(2, "ada@example.org", "fail"),
    )
    .await;
    send_raw(
        &m,
        "eve@example.org",
        &agent.0,
        message(3, "eve@example.org", "pass"),
    )
    .await;
    // The same message again (a replay).
    send_raw(
        &m,
        "ada@example.org",
        &agent.0,
        message(1, "ada@example.org", "pass"),
    )
    .await;
    wait_for(
        &m,
        &agent,
        &Query {
            unread_only: true,
            ..Default::default()
        },
        4,
    )
    .await;

    let out = inbound::poll(&db, &env, &m.settings, scope, account.id)
        .await
        .unwrap();
    assert_eq!(out.accepted.len(), 1, "{out:?}");
    assert_eq!(
        out.accepted[0].request,
        "Command 1\n\nAdd milk to my shopping list."
    );
    let mut reasons: Vec<&str> = out.refused.iter().map(|r| r.reason).collect();
    reasons.sort_unstable();
    assert_eq!(reasons, vec!["not_authenticated", "unknown_sender"]);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_commands WHERE account_id = $1")
        .bind(account.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(rows, 3, "the replayed copy is not recorded twice");

    // Everything looked at is now read: a second check finds nothing.
    let again = inbound::poll(&db, &env, &m.settings, scope, account.id)
        .await
        .unwrap();
    assert!(again.accepted.is_empty() && again.refused.is_empty());
    assert_eq!(inbound::due(&db, 10).await.unwrap().len(), 1);
}

fn xoauth2(user: &str, token: &str) -> Credentials {
    Credentials {
        username: user.into(),
        password: Zeroizing::new(token.into()),
        xoauth2: true,
    }
}

/// GreenMail takes a mailbox's password as its OAuth access token over SMTP. The fake
/// authorization server hands out that password as the access token.
#[tokio::test]
async fn accounts_signed_in_with_oauth_send_with_xoauth2() {
    use bragnan_oauth::{Provider, Purpose, flow, testing};
    let m = mail();
    let db = fresh_db().await;
    let scope = seed(&db).await;
    let env = bragnan_vault::Envelope::new(std::sync::Arc::new(bragnan_vault::Keyring::from_key(
        1, [5u8; 32],
    )));
    let ada = mailbox("ada").await;
    let bob = mailbox("bob").await;
    let fake = testing::start(testing::Options {
        email: ada.0.clone(),
        fixed_access_token: Some(ada.1.clone()),
        ..Default::default()
    })
    .await;
    let settings = Settings {
        oauth: bragnan_oauth::Clients {
            google: Some(std::sync::Arc::new(fake.app())),
            microsoft: None,
            dropbox: None,
            google_drive_full: false,
            redirect_uri: "http://bragnan.invalid/api/v1/oauth/callback".into(),
            private_origins: std::sync::Arc::new(vec![fake.issuer.clone()]),
            subscriptions: Default::default(),
        },
        ..m.settings.clone()
    };

    // The server refuses a wrong token.
    assert!(
        smtp::test(&m.smtp, &xoauth2(&ada.0, "not-the-token"), &settings)
            .await
            .is_err()
    );

    let start = flow::Start {
        provider: Provider::Google,
        purpose: Purpose::Mail,
        target_id: None,
        connection_id: None,
        extra: serde_json::json!({}),
        login_hint: Some(ada.0.clone()),
    };
    let url = flow::begin(&db, &env, &settings.oauth, scope, start, None)
        .await
        .unwrap();
    let back = fake.consent(&url).await;
    let done = flow::complete(
        &db,
        &env,
        &settings.oauth,
        scope,
        &back["state"],
        Some(&back["code"]),
        None,
    )
    .await
    .unwrap();
    assert_eq!(done.account, ada.0);

    // GreenMail's IMAP has no XOAUTH2: its folders are read with the password for this test.
    let folders = imap::test(&m.imap, &creds(&ada.0, &ada.1), &m.settings)
        .await
        .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let account = accounts::create(
        &mut tx,
        &env,
        scope,
        accounts::NewAccount {
            label: "Work".into(),
            address: ada.0.clone(),
            display_name: None,
            imap: m.imap.clone(),
            smtp: m.smtp.clone(),
            username: ada.0.clone(),
            secret: accounts::NewSecret::OAuth(done.connection_id),
        },
        &folders,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(account.auth, "oauth");
    assert_eq!(account.oauth_provider.as_deref(), Some("google"));
    let sealed: Option<Vec<u8>> = sqlx::query_scalar("SELECT ciphertext FROM mail_accounts WHERE id = $1")
        .bind(account.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(sealed.is_none(), "an OAuth account keeps no password");

    let c = accounts::credentials(&db, &env, &settings, scope, &account)
        .await
        .unwrap();
    assert!(c.xoauth2);
    let message = compose::build(
        &ada.0,
        None,
        &Outgoing {
            to: vec![bob.0.clone()],
            subject: "Signed in with OAuth".into(),
            body: "Sent with XOAUTH2.".into(),
            ..Default::default()
        },
    )
    .unwrap();
    smtp::send(&m.smtp, &c, &settings, message).await.unwrap();
    wait_for(
        &m,
        &bob,
        &Query {
            subject: Some("OAuth".into()),
            ..Default::default()
        },
        1,
    )
    .await;

    // Once the connection is gone, the account needs a new sign-in and has no credentials.
    assert!(
        bragnan_oauth::connections::remove(&db, &env, &settings.oauth, scope, done.connection_id)
            .await
            .unwrap()
    );
    let mut tx = db.scoped(scope).await.unwrap();
    let after = accounts::get(&mut tx, account.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(after.status, "needs_sign_in");
    assert!(
        accounts::credentials(&db, &env, &settings, scope, &after)
            .await
            .is_err()
    );
}

/// A scripted IMAP server that only knows XOAUTH2, LIST and LOGOUT. Returns its address and the
/// SASL responses it received.
async fn xoauth2_imap(expected: String) -> (Server, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use base64::Engine;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            let expected = expected.clone();
            let log = log.clone();
            tokio::spawn(async move {
                w.write_all(b"* OK [CAPABILITY IMAP4rev1 AUTH=XOAUTH2] ready\r\n")
                    .await
                    .unwrap();
                while let Ok(Some(line)) = lines.next_line().await {
                    let (tag, command) = line.split_once(' ').unwrap_or((&line, ""));
                    let tag = tag.to_owned();
                    let reply = if command.eq_ignore_ascii_case("AUTHENTICATE XOAUTH2") {
                        w.write_all(b"+ \r\n").await.unwrap();
                        let answer = lines.next_line().await.unwrap().unwrap_or_default();
                        let decoded = base64::engine::general_purpose::STANDARD
                            .decode(answer.trim())
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_default();
                        log.lock().unwrap().push(decoded.clone());
                        if decoded == expected {
                            format!("{tag} OK authenticated\r\n")
                        } else {
                            // The error challenge, answered by an empty line.
                            w.write_all(b"+ eyJzdGF0dXMiOiI0MDEifQ==\r\n").await.unwrap();
                            let _ = lines.next_line().await;
                            format!("{tag} NO [AUTHENTICATIONFAILED] invalid credentials\r\n")
                        }
                    } else if command.starts_with("LIST") {
                        format!("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n{tag} OK LIST done\r\n")
                    } else if command.eq_ignore_ascii_case("LOGOUT") {
                        w.write_all(format!("* BYE\r\n{tag} OK\r\n").as_bytes())
                            .await
                            .unwrap();
                        break;
                    } else {
                        format!("{tag} BAD unknown\r\n")
                    };
                    w.write_all(reply.as_bytes()).await.unwrap();
                }
            });
        }
    });
    (
        Server {
            host: "127.0.0.1".into(),
            port,
            security: Security::None,
        },
        seen,
    )
}

#[tokio::test]
async fn imap_signs_in_with_xoauth2() {
    let expected = "user=ada@example.test\x01auth=Bearer at-123\x01\x01".to_owned();
    let (server, seen) = xoauth2_imap(expected.clone()).await;
    let settings = Settings {
        private_hosts: vec![format!("127.0.0.1:{}", server.port)],
        ..Default::default()
    };
    let folders = imap::test(&server, &xoauth2("ada@example.test", "at-123"), &settings)
        .await
        .unwrap();
    assert!(folders.all.iter().any(|f| f == "INBOX"));

    let refused = imap::test(&server, &xoauth2("ada@example.test", "expired"), &settings).await;
    assert!(refused.is_err());
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0], expected);
}

/// A server without MOVE: the emails are copied, then these very ones leave the folder. One that cannot name which
/// ones leave is refused before anything changes.
#[tokio::test]
async fn emails_move_without_the_move_command() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    for (can, wanted) in [
        (
            "MOVE UIDPLUS",
            vec!["SELECT \"INBOX\"", "UID MOVE 3,5 \"Archive\""],
        ),
        (
            "UIDPLUS",
            vec![
                "SELECT \"INBOX\"",
                "UID COPY 3,5 \"Archive\"",
                "UID STORE 3,5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 3,5",
            ],
        ),
        ("IDLE", vec![]),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            w.write_all(b"* OK ready\r\n").await.unwrap();
            let mut heard = Vec::new();
            while let Ok(Some(line)) = lines.next_line().await {
                let (tag, command) = line.split_once(' ').unwrap();
                let news = match command.split(' ').next().unwrap() {
                    "CAPABILITY" => format!("* CAPABILITY IMAP4rev1 {can}\r\n"),
                    "LOGIN" | "LOGOUT" => String::new(),
                    _ => {
                        heard.push(command.to_owned());
                        String::new()
                    }
                };
                w.write_all(format!("{news}{tag} OK done\r\n").as_bytes())
                    .await
                    .unwrap();
                if command == "LOGOUT" {
                    break;
                }
            }
            heard
        });
        let at = Server {
            host: "127.0.0.1".into(),
            port,
            security: Security::None,
        };
        let settings = Settings {
            private_hosts: vec![format!("127.0.0.1:{port}")],
            ..Default::default()
        };
        let mut s = Session::open(&at, &creds("ada", "pw"), &settings).await.unwrap();
        let moved = s.put("INBOX", &[3, 5], "Archive").await;
        s.logout().await;
        assert_eq!(moved.is_ok(), !wanted.is_empty(), "{can}");
        if let Err(e) = moved {
            assert_eq!(e.fields[0].code, "cannot_move");
        }
        assert_eq!(server.await.unwrap(), wanted, "{can}");
    }
}
