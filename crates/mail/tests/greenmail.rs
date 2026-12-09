//! Email against a real IMAP and SMTP server: the GreenMail container of the development stack
//! (`make up`). Each test creates its own mailboxes through GreenMail's API.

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
            password: Zeroizing::new(agent.1.clone()),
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
