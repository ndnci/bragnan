//! Ways out against a real database: a member's own serves them alone and is seen by nobody else, one of the
//! instance serves everyone and is changed by who manages the server; the secret is sealed and never shown;
//! and which one a request takes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_net::way_out::Failure;
use bragnan_vault::{Envelope, Keyring};
use bragnan_ways_out::{Changes, Kind, New, OnFailure, OwnRules, Rule, Seen, Use, WayOut};
use uuid::Uuid;

async fn user(db: &Db, tenant: Uuid, role: &str) -> Scope {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, role_id) VALUES ($1, $2, $3, 'A', provided_role($2, $4))",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .bind(role)
    .execute(db.system())
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: id,
    }
}

fn proxy(label: &str) -> New {
    New {
        instance: false,
        label: label.into(),
        service: "own_proxy".into(),
        kind: Kind::Http,
        host: Some("proxy.example.com".into()),
        port: Some(8080),
        username: Some("me".into()),
        exit_node: None,
        secret: Some("a-long-secret".into()),
        uses: vec![Use::Pages, Use::Browser],
        rule: Rule::Always,
        own_rules: OwnRules::new(),
        sites: Vec::new(),
        on_failure: OnFailure::Stop,
        enabled: true,
    }
}

struct World {
    db: Db,
    env: Envelope,
}

impl World {
    async fn add(&self, who: Scope, n: New) -> Result<WayOut, Error> {
        let mut tx = self.db.scoped(who).await?;
        let w = bragnan_ways_out::create(&mut tx, &self.env, who, n).await?;
        tx.commit().await.unwrap();
        Ok(w)
    }

    async fn change(&self, who: Scope, id: Uuid, c: Changes) -> Result<WayOut, Error> {
        let mut tx = self.db.scoped(who).await?;
        let w = bragnan_ways_out::update(&mut tx, &self.env, who, id, c).await?;
        tx.commit().await.unwrap();
        Ok(w)
    }

    async fn seen(&self, who: Scope) -> Vec<String> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let all = bragnan_ways_out::list(&mut tx).await.unwrap();
        all.into_iter().map(|w| w.label).collect()
    }

    async fn taken(&self, who: Scope, what: Use) -> Option<(String, bool)> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let p = bragnan_ways_out::pick(&mut tx, &self.env, what).await.unwrap();
        p.map(|p| (p.label, p.only_when_refused))
    }
}

fn codes(e: Error) -> Vec<(String, String)> {
    e.fields.into_iter().map(|f| (f.field, f.code)).collect()
}

#[tokio::test]
async fn each_serves_who_it_is_for() {
    let db = fresh_db().await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let w = World { db, env };
    let tenant = Uuid::now_v7();
    let (owner, member, stranger) = (
        user(&w.db, tenant, "owner").await,
        user(&w.db, tenant, "member").await,
        user(&w.db, Uuid::now_v7(), "owner").await,
    );

    // A member does not decide for the instance.
    let for_all = |label: &str| New {
        instance: true,
        uses: vec![Use::Pages, Use::Apis],
        ..proxy(label)
    };
    assert!(w.add(member, for_all("no")).await.is_err());
    let all = w.add(owner, for_all("for all")).await.unwrap();
    let own = w.add(member, proxy("mine")).await.unwrap();
    assert_eq!(w.seen(member).await, ["mine", "for all"]);
    assert_eq!(w.seen(owner).await, ["for all"]);
    assert!(w.seen(stranger).await.is_empty());

    // The member's own first; the instance's for what theirs is not for.
    assert_eq!(w.taken(member, Use::Pages).await, Some(("mine".into(), false)));
    assert_eq!(w.taken(member, Use::Apis).await, Some(("for all".into(), false)));
    assert_eq!(w.taken(owner, Use::Pages).await, Some(("for all".into(), false)));
    assert_eq!(w.taken(member, Use::Code).await, None);
    assert_eq!(w.taken(stranger, Use::Pages).await, None);

    // Turned off, or found to leave the server's address in sight: not taken.
    let off = Changes {
        enabled: Some(false),
        ..Changes::default()
    };
    assert_eq!(
        w.change(member, all.id, off.clone()).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    assert_eq!(
        w.change(owner, own.id, off.clone()).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    w.change(member, own.id, off).await.unwrap();
    assert_eq!(w.taken(member, Use::Pages).await, Some(("for all".into(), false)));
    let mut tx = w.db.scoped(owner).await.unwrap();
    let same = Seen::Same("203.0.113.7".into(), Some("FR".into()));
    let checked = bragnan_ways_out::checked(&mut tx, all.id, &same).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (checked.status.as_str(), checked.seen_country.as_deref()),
        ("same_address", Some("FR"))
    );
    assert_eq!(w.taken(member, Use::Pages).await, None);

    // Somewhere else: to be checked again.
    let moved = Changes {
        host: Some("other.example.com".into()),
        secret: Some("another-secret".into()),
        rule: Some(Rule::Refused),
        ..Changes::default()
    };
    assert_eq!(w.change(owner, all.id, moved).await.unwrap().status, "unchecked");
    assert_eq!(w.taken(member, Use::Pages).await, Some(("for all".into(), true)));

    let mut tx = w.db.scoped(member).await.unwrap();
    assert!(bragnan_ways_out::delete(&mut tx, member, all.id).await.is_err());
    bragnan_ways_out::delete(&mut tx, member, own.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.seen(member).await, ["for all"]);
}

#[tokio::test]
async fn the_secret_is_sealed_and_goes_nowhere_else() {
    let db = fresh_db().await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let w = World { db, env };
    let me = user(&w.db, Uuid::now_v7(), "member").await;
    let made = w.add(me, proxy("mine")).await.unwrap();
    assert!(made.has_secret);
    assert!(!serde_json::to_string(&made).unwrap().contains("a-long-secret"));
    let kept: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM ways_out WHERE id = $1")
        .bind(made.id)
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains("a-long-secret"));

    // The password of a proxy is not sent to another one: it is asked again.
    let elsewhere = Changes {
        host: Some("evil.example.com".into()),
        ..Changes::default()
    };
    let e = w.change(me, made.id, elsewhere).await.unwrap_err();
    assert_eq!(codes(e), [("secret".to_owned(), "again".to_owned())]);
    // The rest changes without it.
    let renamed = Changes {
        label: Some("Home".into()),
        ..Changes::default()
    };
    let now = w.change(me, made.id, renamed).await.unwrap();
    assert!(now.has_secret && now.label == "Home");
}

#[tokio::test]
async fn what_is_wrong_is_said_field_by_field() {
    let db = fresh_db().await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let w = World { db, env };
    let me = user(&w.db, Uuid::now_v7(), "member").await;
    let wrong = |n: New| async { codes(w.add(me, n).await.unwrap_err()) };
    let said = |f: &str, c: &str| vec![(f.to_owned(), c.to_owned())];

    let n = proxy("x");
    assert_eq!(
        wrong(New {
            host: None,
            ..n.clone()
        })
        .await,
        said("host", "required")
    );
    assert_eq!(
        wrong(New {
            host: Some("a b".into()),
            ..n.clone()
        })
        .await,
        said("host", "invalid")
    );
    assert_eq!(
        wrong(New {
            username: None,
            ..n.clone()
        })
        .await,
        said("username", "required")
    );
    assert_eq!(
        wrong(New {
            username: Some("a:b".into()),
            ..n.clone()
        })
        .await,
        said("username", "invalid")
    );
    assert_eq!(
        wrong(New {
            uses: vec![],
            ..n.clone()
        })
        .await,
        said("uses", "required")
    );
    assert_eq!(
        wrong(New {
            rule: Rule::Sites,
            ..n.clone()
        })
        .await,
        said("sites", "required")
    );
    let sites = New {
        rule: Rule::Sites,
        sites: vec!["https://www.Shop.example/x".into(), "shop.example".into()],
        ..n.clone()
    };
    assert_eq!(w.add(me, sites).await.unwrap().sites, ["shop.example"]);

    // A key of 32 bytes, made up.
    let key = "a2tra2tra2tra2tra2tra2tra2tra2tra2tra2tra2s=";
    let file = format!(
        "[Interface]\nPrivateKey = {key}\nAddress = 10.0.0.2/32\n[Peer]\nPublicKey = {key}\nEndpoint = home.example:51820\n"
    );
    let whole = format!("{file}AllowedIPs = 0.0.0.0/0\n");
    let home = |secret: Option<&str>| New {
        kind: Kind::Wireguard,
        service: "home_router".into(),
        secret: secret.map(Into::into),
        ..n.clone()
    };
    assert_eq!(wrong(home(None)).await, said("secret", "required"));
    assert_eq!(
        wrong(home(Some("a photo"))).await,
        said("secret", "wireguard_file")
    );
    // One that only reaches the machines at home is no way out.
    assert_eq!(wrong(home(Some(&file))).await, said("secret", "wireguard_route"));
    assert!(w.add(me, home(Some(&whole))).await.unwrap().host.is_none());

    // Why a check saw nothing has the word the screens know.
    let made = w.add(me, n).await.unwrap();
    let mut tx = w.db.scoped(me).await.unwrap();
    let seen = Seen::Nothing(Failure::Login);
    assert_eq!(
        bragnan_ways_out::checked(&mut tx, made.id, &seen)
            .await
            .unwrap()
            .status,
        "login"
    );
}

#[tokio::test]
async fn each_use_follows_its_own_choice_and_may_go_on_by_the_server() {
    let db = fresh_db().await;
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let w = World { db, env };
    let me = user(&w.db, Uuid::now_v7(), "member").await;
    let picked = |what: Use| {
        let w = &w;
        async move {
            let mut tx = w.db.scoped(me).await.unwrap();
            bragnan_ways_out::pick(&mut tx, &w.env, what).await.unwrap()
        }
    };
    let n = New {
        uses: vec![Use::Pages, Use::Mail, Use::Models],
        rule: Rule::Refused,
        ..proxy("mine")
    };
    let made = w.add(me, n.clone()).await.unwrap();
    assert_eq!(made.on_failure, OnFailure::Stop);
    // A page says that it refuses the server; a mailbox and a model do not.
    let p = picked(Use::Pages).await.unwrap();
    assert!(p.only_when_refused && !p.or_directly);
    assert!(!picked(Use::Mail).await.unwrap().only_when_refused);
    // Nothing that was not chosen.
    assert!(picked(Use::Calendars).await.is_none() && picked(Use::Searches).await.is_none());

    // A choice of its own that names sites needs them.
    let own = |u: Use, r: Rule| OwnRules::from([(u.as_str().to_owned(), r)]);
    let only_some = Changes {
        own_rules: Some(own(Use::Models, Rule::Sites)),
        ..Changes::default()
    };
    let e = w.change(me, made.id, only_some.clone()).await.unwrap_err();
    assert_eq!(codes(e), [("sites".to_owned(), "required".to_owned())]);
    let changed = Changes {
        sites: Some(vec!["models.example".into()]),
        on_failure: Some(OnFailure::Server),
        ..only_some
    };
    let now = w.change(me, made.id, changed).await.unwrap();
    assert_eq!(
        (now.own_rules, now.on_failure),
        (own(Use::Models, Rule::Sites), OnFailure::Server)
    );
    let p = picked(Use::Models).await.unwrap();
    assert!(p.or_directly && p.sites.hold("api.models.example") && !p.sites.hold("other.example"));
    // The others keep the choice made for all, for every site.
    let p = picked(Use::Pages).await.unwrap();
    assert!(p.only_when_refused && p.sites.hold("other.example"));
    // A check looks for its failure: it never goes round it.
    let mut tx = w.db.scoped(me).await.unwrap();
    assert!(
        !bragnan_ways_out::one(&mut tx, &w.env, made.id)
            .await
            .unwrap()
            .or_directly
    );

    let strange = New {
        own_rules: OwnRules::from([("files".to_owned(), Rule::Always)]),
        ..n
    };
    assert_eq!(
        codes(w.add(me, strange).await.unwrap_err()),
        [("own_rules".to_owned(), "invalid".to_owned())]
    );
}
