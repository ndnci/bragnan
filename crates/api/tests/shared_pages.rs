//! Pages shown to others (ADR-0270) through the API: people of the instance see or change a page and only that, visitors of the
//! web see what may be shown and nothing else, and what is taken back is gone at once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const JSON: &str = "application/json";

struct Who {
    session: String,
    csrf: String,
}

impl Who {
    fn from(h: &HeaderMap) -> Self {
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Who {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
        }
    }
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn send(app: &Router, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, JSON)
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let (s, _, v) = call(app, req).await;
    (s, v)
}

/// Ada, who set the instance up, Bob, whom she invited, and the space they share.
async fn instance_and_db(on: bool) -> (Router, Who, Who, String, Db) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-shared-pages-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_PUBLIC_PAGES" => Some(if on { "on" } else { "off" }.into()),
        _ => None,
    })
    .expect("config");
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let setup = json!({ "token": token.expose(), "email": "ada@example.test",
                        "password": "correct horse battery staple", "display_name": "Ada", "locale": "en",
                        "timezone": "Europe/Paris" });
    let (_, h, _) = call(&app, public("/api/v1/setup/bootstrap", setup)).await;
    let ada = Who::from(&h);
    let home = json!({ "kind": "family", "name": "Home" });
    let (_, home) = send(&app, &ada, "POST", "/api/v1/workspaces", home).await;
    let bob = json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" });
    let (_, invited) = send(&app, &ada, "POST", "/api/v1/invitations", bob).await;
    let link = invited["link"].as_str().unwrap();
    let accept = json!({ "token": link.split("token=").nth(1).unwrap(), "display_name": "Bob",
                         "password": "another long passphrase", "locale": "en", "timezone": "UTC" });
    let (_, h, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    let home = home["id"].as_str().unwrap().to_owned();
    (app, ada, Who::from(&h), home, db)
}

async fn instance(on: bool) -> (Router, Who, Who, String) {
    let (app, ada, bob, home, _) = instance_and_db(on).await;
    (app, ada, bob, home)
}

const PAGES: &str = "/api/v1/pages";

/// A page of Ada with a note, her tasks and a table of the space they share. Its address and the table.
async fn trip(app: &Router, ada: &Who, home: &str) -> (String, String) {
    let table = json!({ "name": "Costs", "workspace_id": home, "fields": [
        { "name": "What", "kind": "text" },
        { "name": "Price", "kind": "money", "options": { "currency": "EUR" } },
    ] });
    let (s, table) = send(app, ada, "POST", "/api/v1/tables", table).await;
    assert_eq!(s, StatusCode::CREATED, "{table}");
    let table = table["id"].as_str().unwrap().to_owned();
    let rows = json!({ "rows": [{ "cells": { "What": "Train", "Price": 68 } }] });
    let (s, said) = send(app, ada, "POST", &format!("/api/v1/tables/{table}/rows"), rows).await;
    assert!(s.is_success(), "{said}");

    let (s, page) = send(app, ada, "POST", PAGES, json!({ "name": "Trip" })).await;
    assert_eq!(s, StatusCode::CREATED, "{page}");
    let page = format!("{PAGES}/{}", page["id"].as_str().unwrap());
    for tile in [
        json!({ "kind": "note", "config": { "text": "Tickets first" } }),
        json!({ "kind": "tasks" }),
        json!({ "kind": "ask" }),
        json!({ "kind": "table", "config": { "table_id": table } }),
    ] {
        let (s, said) = send(app, ada, "POST", &format!("{page}/tiles"), tile).await;
        assert!(s.is_success(), "{said}");
    }
    (page, table)
}

async fn names(app: &Router, w: &Who) -> Vec<String> {
    let (_, all) = send(app, w, "GET", PAGES, Value::Null).await;
    let all = all.as_array().unwrap().iter();
    all.map(|p| p["name"].as_str().unwrap().to_owned()).collect()
}

/// What a visitor without an account is answered.
async fn visit(app: &Router, asked: Value) -> (StatusCode, Value) {
    let req = Request::post("/api/v1/shared/page")
        .header(header::CONTENT_TYPE, JSON)
        .body(Body::from(asked.to_string()))
        .unwrap();
    let (s, _, v) = call(app, req).await;
    (s, v)
}

fn slug(public: &Value) -> String {
    public["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn somebody_invited_sees_or_changes_a_page_and_no_more() {
    let (app, ada, bob, home) = instance(true).await;
    let (page, _) = trip(&app, &ada, &home).await;
    let shares = format!("{page}/shares");
    let note = json!({ "kind": "note", "config": { "text": "From Bob" } });

    // Nothing is seen before it is shared.
    assert!(names(&app, &bob).await.is_empty());
    for (method, at) in [
        ("GET", page.clone()),
        ("GET", shares.clone()),
        ("DELETE", page.clone()),
    ] {
        let (s, v) = send(&app, &bob, method, &at, Value::Null).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {at}: {v}");
    }

    let (_, who) = send(&app, &ada, "GET", &shares, Value::Null).await;
    let people = who["candidates"].as_array().unwrap();
    let bob_id = people.iter().find(|c| c["name"] == "Bob").unwrap()["user_id"].clone();
    // Somebody of no space of hers, or nobody at all.
    for wrong in [
        json!({}),
        json!({ "user_id": uuid::Uuid::now_v7() }),
        json!({ "user_id": bob_id, "workspace_id": home }),
    ] {
        let (s, v) = send(&app, &ada, "PUT", &shares, wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }

    let (s, v) = send(&app, &ada, "PUT", &shares, json!({ "user_id": bob_id })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(names(&app, &bob).await, ["Trip"]);
    let told = async |w: &Who| {
        let (_, all) = send(&app, w, "GET", "/api/v1/notifications", Value::Null).await;
        let all = all["items"].as_array().or(all.as_array()).unwrap().clone();
        let of_pages = all.into_iter().filter(|n| n["kind"] == "page.shared");
        of_pages
            .map(|n| n["body"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(told(&bob).await, ["Ada shared this page with you."]);
    assert!(told(&ada).await.is_empty());
    let (_, seen) = send(&app, &bob, "GET", &page, Value::Null).await;
    assert_eq!(seen["tiles"].as_array().unwrap().len(), 4, "{seen}");
    // He sees it, and that is all.
    for (method, at, body) in [
        ("PATCH", page.clone(), json!({ "name": "Mine" })),
        ("POST", format!("{page}/tiles"), note.clone()),
        (
            "PUT",
            shares.clone(),
            json!({ "user_id": bob_id, "can_change": true }),
        ),
        ("PUT", format!("{page}/public"), json!({})),
        ("DELETE", page.clone(), Value::Null),
    ] {
        let (s, v) = send(&app, &bob, method, &at, body).await;
        assert!(
            matches!(s, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "{method} {at}: {s} {v}"
        );
    }

    let may = json!({ "user_id": bob_id, "can_change": true });
    let (s, v) = send(&app, &ada, "PUT", &shares, may).await;
    assert_eq!(
        (s, v["shares"].as_array().unwrap().len()),
        (StatusCode::OK, 1),
        "{v}"
    );
    let (s, v) = send(&app, &bob, "POST", &format!("{page}/tiles"), note).await;
    assert!(s.is_success(), "{v}");
    let (_, seen) = send(&app, &ada, "GET", &page, Value::Null).await;
    assert_eq!(seen["tiles"].as_array().unwrap().len(), 5, "{seen}");
    // Whoever changes it does not decide who sees it, nor deletes it.
    for (method, at, body) in [
        ("PUT", shares.clone(), json!({ "workspace_id": home })),
        ("PUT", format!("{page}/public"), json!({})),
        ("DELETE", page.clone(), Value::Null),
    ] {
        let (s, v) = send(&app, &bob, method, &at, body).await;
        assert!(
            matches!(s, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "{method} {at}: {s} {v}"
        );
    }

    let (s, v) = send(&app, &bob, "POST", &format!("{page}/leave"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(names(&app, &bob).await.is_empty());

    // With the whole space, one member cannot leave it; taken back, it is gone for all of them.
    let (_, v) = send(&app, &ada, "PUT", &shares, json!({ "workspace_id": home })).await;
    // Those of the space see that it is shown there.
    let (_, seen) = send(&app, &bob, "GET", PAGES, Value::Null).await;
    assert_eq!(seen[0]["spaces"], json!([home]));
    let share = v["shares"][0]["id"].as_str().unwrap();
    assert_eq!(names(&app, &bob).await, ["Trip"]);
    let (s, _) = send(&app, &bob, "POST", &format!("{page}/leave"), Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = send(&app, &ada, "DELETE", &format!("{shares}/{share}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(names(&app, &bob).await.is_empty());
    assert_eq!(names(&app, &ada).await, ["Trip"]);
}

#[tokio::test]
async fn visitors_see_what_may_be_shown_and_nothing_once_it_is_taken_off() {
    let (app, ada, _, home) = instance(true).await;
    let (page, table) = trip(&app, &ada, &home).await;
    let public = format!("{page}/public");

    // A last day in the past, a short password, and a page listed that asks for one.
    for wrong in [
        json!({ "expires_at": "2020-01-01T00:00:00Z" }),
        json!({ "locked": true, "password": "short" }),
        json!({ "locked": true, "password": "long enough", "listed": true }),
    ] {
        let (s, v) = send(&app, &ada, "PUT", &public, wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    let (s, put) = send(&app, &ada, "PUT", &public, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let slug = slug(&put);

    let (s, v) = visit(&app, json!({ "slug": slug })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let tiles = v["page"]["shown"]["tiles"].as_array().unwrap();
    let kinds: Vec<_> = tiles.iter().map(|t| t["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["note", "table"], "{v}");
    let shown = tiles[1]["config"]["table"].clone();
    assert_eq!(
        (&shown["name"], &shown["total"]),
        (&json!("Costs"), &json!(1)),
        "{shown}"
    );
    // Neither who made it nor what is behind the table.
    for hidden in [table.as_str(), "ada@example.test", "Ada", &home] {
        assert!(!v.to_string().contains(hidden), "{hidden}: {v}");
    }

    // It is a copy: what changes is seen when it is put there again, at the same address.
    let note = json!({ "kind": "note", "config": { "text": "Later" } });
    send(&app, &ada, "POST", &format!("{page}/tiles"), note).await;
    let (_, v) = visit(&app, json!({ "slug": slug })).await;
    assert!(!v.to_string().contains("Later"), "{v}");
    let (_, mine) = send(&app, &ada, "GET", "/api/v1/me/public-pages", Value::Null).await;
    assert_eq!(
        (&mine[0]["outdated"], &mine[0]["opened"]),
        (&json!(true), &json!(2)),
        "{mine}"
    );
    let locked = json!({ "locked": true, "password": "only for us" });
    let (_, again) = send(&app, &ada, "PUT", &public, locked).await;
    assert_eq!(again["url"], put["url"]);

    // With a password it says nothing, not even its name.
    let (_, v) = visit(&app, json!({ "slug": slug })).await;
    assert_eq!(v, json!({ "locked": true, "page": null }));
    let head = Request::get(format!("/api/v1/shared/page/{slug}"))
        .body(Body::empty())
        .unwrap();
    let (_, _, head) = call(&app, head).await;
    assert_eq!(head, json!({ "listed": false, "name": null }));
    let (s, v) = visit(&app, json!({ "slug": slug, "password": "not this one" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "incorrect", "{v}");
    let (_, v) = visit(&app, json!({ "slug": slug, "password": "only for us" })).await;
    assert!(v.to_string().contains("Later"), "{v}");
    let pass = v["page"]["pass"].as_str().unwrap();
    let (_, v) = visit(&app, json!({ "slug": slug, "pass": pass })).await;
    assert_eq!(v["locked"], false, "{v}");

    let (s, _) = send(&app, &ada, "DELETE", &public, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = visit(&app, json!({ "slug": slug, "pass": pass })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn nothing_goes_on_the_web_while_it_is_off() {
    let (app, ada, _, home) = instance(false).await;
    let (page, _) = trip(&app, &ada, &home).await;
    let (s, v) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "feature_off", "{v}");
    // People of the instance are another matter.
    let (s, _) = send(
        &app,
        &ada,
        "PUT",
        &format!("{page}/shares"),
        json!({ "workspace_id": home }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

/// What the web app and Caddy are told of a domain.
async fn at(app: &Router, domain: &str) -> (StatusCode, Value) {
    let asked = Request::get(format!("/api/v1/domains/allowed?domain={domain}"))
        .body(Body::empty())
        .unwrap();
    let (s, _, v) = call(app, asked).await;
    (s, v)
}

#[tokio::test]
async fn a_domain_kept_for_pages_opens_one_and_lets_go_of_it() {
    let (app, ada, bob, home, db) = instance_and_db(true).await;
    let mut ids = Vec::new();
    for name in ["trip.example.test", "old.example.test"] {
        let (s, v) = send(
            &app,
            &ada,
            "POST",
            "/api/v1/admin/domains",
            json!({ "domain": name }),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        ids.push(v["id"].as_str().unwrap().to_owned());
    }
    let (trip_id, old_id) = (ids[0].clone(), ids[1].clone());
    let keep = format!("/api/v1/admin/domains/{trip_id}/pages");

    // Its records first, and an administrator only.
    let (s, v) = send(&app, &ada, "PUT", &keep, json!({ "on": true })).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::CONFLICT, &json!("not_verified")),
        "{v}"
    );
    sqlx::query("UPDATE instance_domains SET status = 'verified', verified_at = now()")
        .execute(db.system())
        .await
        .unwrap();
    let (s, _) = send(&app, &bob, "PUT", &keep, json!({ "on": true })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = send(&app, &ada, "PUT", &keep, json!({ "on": true })).await;
    assert_eq!(
        (s, &v["for_pages"], &v["has_page"]),
        (StatusCode::OK, &json!(true), &json!(false)),
        "{v}"
    );

    // Nothing is there yet: it goes to the main domain, as the other one does.
    let (s, v) = at(&app, "trip.example.test").await;
    assert_eq!((s, &v["page"]), (StatusCode::OK, &Value::Null), "{v}");

    // Everybody sees the one kept, and only that one can be chosen.
    let (_, all) = send(&app, &bob, "GET", "/api/v1/me/page-domains", Value::Null).await;
    assert_eq!(
        all,
        json!([{ "id": trip_id, "domain": "trip.example.test", "reached": true, "page_id": null, "taken": false }])
    );
    let (page, _) = trip(&app, &ada, &home).await;
    let public = format!("{page}/public");
    let (s, v) = send(&app, &ada, "PUT", &public, json!({ "domain_id": old_id })).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("invalid")),
        "{v}"
    );
    let (s, put) = send(&app, &ada, "PUT", &public, json!({ "domain_id": trip_id })).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    assert_eq!(put["url"], "https://trip.example.test");
    let slug = put["address"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned();
    assert_eq!(at(&app, "trip.example.test").await.1["page"], slug);
    assert_eq!(at(&app, "old.example.test").await.1["page"], Value::Null);

    // One page for each: somebody else is told that one is there, and not whose.
    let (_, all) = send(&app, &bob, "GET", "/api/v1/me/page-domains", Value::Null).await;
    assert_eq!(
        (&all[0]["taken"], &all[0]["page_id"]),
        (&json!(true), &Value::Null),
        "{all}"
    );
    let (_, theirs) = send(&app, &bob, "POST", PAGES, json!({ "name": "Mine" })).await;
    let theirs = format!("{PAGES}/{}", theirs["id"].as_str().unwrap());
    let note = json!({ "kind": "note", "config": { "text": "From Bob" } });
    send(&app, &bob, "POST", &format!("{theirs}/tiles"), note).await;
    let (s, v) = send(
        &app,
        &bob,
        "PUT",
        &format!("{theirs}/public"),
        json!({ "domain_id": trip_id }),
    )
    .await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("domain_taken")),
        "{v}"
    );

    // A page whose day has passed is not opened by its domain either.
    sqlx::query("UPDATE public_pages SET expires_at = now() - interval '1 minute'")
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(at(&app, "trip.example.test").await.1["page"], Value::Null);
    let (s, _) = send(&app, &ada, "PUT", &public, json!({ "domain_id": trip_id })).await;
    assert_eq!(s, StatusCode::OK);

    // A domain that no longer leads here: the address on the main one is given.
    sqlx::query("UPDATE instance_domains SET status = 'failing' WHERE domain = 'trip.example.test'")
        .execute(db.system())
        .await
        .unwrap();
    let (_, mine) = send(&app, &ada, "GET", "/api/v1/me/public-pages", Value::Null).await;
    assert_eq!(
        (&mine[0]["url"], &mine[0]["domain_reached"]),
        (&put["address"], &json!(false)),
        "{mine}"
    );
    assert_eq!(at(&app, "trip.example.test").await.0, StatusCode::NOT_FOUND);

    // No longer kept: the page stays at its other address.
    let (s, v) = send(&app, &ada, "PUT", &keep, json!({ "on": false })).await;
    assert_eq!((s, &v["has_page"]), (StatusCode::OK, &json!(false)), "{v}");
    let (_, mine) = send(&app, &ada, "GET", "/api/v1/me/public-pages", Value::Null).await;
    assert_eq!(
        (&mine[0]["domain"], &mine[0]["url"]),
        (&Value::Null, &put["address"]),
        "{mine}"
    );
    let (s, _) = visit(&app, json!({ "slug": slug })).await;
    assert_eq!(s, StatusCode::OK);
}

/// A small picture, sent to Files. Its id.
async fn photo(app: &Router, w: &Who, name: &str, shade: u8) -> String {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(60, 40, image::Rgb([shade, 90, 40])))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    brought(app, w, name, png.into_inner()).await
}

/// A file somebody brings: its id.
async fn brought(app: &Router, w: &Who, name: &str, bytes: Vec<u8>) -> String {
    let req = Request::post(format!("/api/v1/files/upload?name={name}"))
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(Body::from(bytes))
        .unwrap();
    let (s, _, file) = call(app, req).await;
    assert!(s.is_success(), "{file}");
    file["id"].as_str().unwrap().to_owned()
}

/// What an address of a picture answers, as somebody or as a visitor: its status and its type.
async fn look(app: &Router, w: Option<&Who>, uri: &str) -> (StatusCode, String) {
    let mut req = Request::get(uri);
    if let Some(w) = w {
        req = req.header(header::COOKIE, format!("bragnan_session={}", w.session));
    }
    let (s, h, _) = call(app, req.body(Body::empty()).unwrap()).await;
    let kind = h
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    (s, kind)
}

#[tokio::test]
async fn a_picture_behind_a_page_is_seen_with_it_and_goes_with_its_file() {
    let (app, ada, bob, home) = instance(true).await;
    let (page, _) = trip(&app, &ada, &home).await;
    let picture = format!("{page}/picture");
    let (sea, hills) = (
        photo(&app, &ada, "sea.png", 10).await,
        photo(&app, &ada, "hills.png", 200).await,
    );

    // How it is shown means nothing without one, and what is not a picture is refused.
    let (s, said) = send(&app, &ada, "PUT", &picture, json!({ "veil": "strong" })).await;
    assert_eq!(
        (s, &said["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("file_id"))
    );
    let (s, _) = send(
        &app,
        &ada,
        "PUT",
        &picture,
        json!({ "file_id": sea, "fit": "around" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, now) = send(
        &app,
        &ada,
        "PUT",
        &picture,
        json!({ "file_id": sea, "blurred": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{now}");
    let first = now["picture"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        now["picture"],
        json!({ "id": first, "ready": null, "fit": "fill", "blurred": true, "veil": "medium", "gone": false })
    );
    let first_at = format!("{picture}/{first}");
    assert_eq!(
        look(&app, Some(&ada), &first_at).await,
        (StatusCode::OK, "image/jpeg".into())
    );
    assert_eq!(look(&app, Some(&bob), &first_at).await.0, StatusCode::NOT_FOUND);

    // Whoever sees the page sees it, and is not given the file. They change it only when they may change the page.
    let (_, shares) = send(&app, &ada, "GET", &format!("{page}/shares"), Value::Null).await;
    let them = shares["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Bob")
        .unwrap()["user_id"]
        .clone();
    let share = |may: bool| json!({ "user_id": them, "can_change": may });
    send(&app, &ada, "PUT", &format!("{page}/shares"), share(false)).await;
    assert_eq!(look(&app, Some(&bob), &first_at).await.0, StatusCode::OK);
    assert_eq!(
        look(&app, Some(&bob), &format!("/api/v1/files/{sea}/content"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (s, _) = send(&app, &bob, "PUT", &picture, json!({ "veil": "light" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    send(&app, &ada, "PUT", &format!("{page}/shares"), share(true)).await;
    // Nobody shows a file they cannot read.
    let (s, _) = send(&app, &bob, "PUT", &picture, json!({ "file_id": hills })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, now) = send(&app, &bob, "PUT", &picture, json!({ "veil": "light" })).await;
    assert_eq!((s, &now["picture"]["veil"]), (StatusCode::OK, &json!("light")));

    // Visitors of the copy on the web see the picture it was made with, until it is made again.
    let (s, public) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{public}");
    let slug = slug(&public);
    let opened = async || visit(&app, json!({ "slug": slug })).await.1["page"].clone();
    let before = opened().await;
    assert_eq!(before["shown"]["picture"]["id"], json!(first));
    let behind = before["behind"].as_str().unwrap().to_owned();
    assert_eq!(
        look(&app, None, &behind).await,
        (StatusCode::OK, "image/jpeg".into())
    );
    assert_eq!(
        look(&app, None, &behind.replace("sig=", "sig=0")).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, now) = send(&app, &ada, "PUT", &picture, json!({ "file_id": hills })).await;
    let second = now["picture"]["id"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert_eq!(
        (&now["picture"]["blurred"], &now["picture"]["veil"]),
        (&json!(true), &json!("light")),
        "a new one is shown as the one before was"
    );
    assert_eq!(opened().await["shown"]["picture"]["id"], json!(first));
    assert_eq!(look(&app, None, &behind).await.0, StatusCode::OK);
    send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(opened().await["shown"]["picture"]["id"], json!(second));
    assert_eq!(
        look(&app, None, &behind).await.0,
        StatusCode::NOT_FOUND,
        "no longer seen"
    );

    // In the trash, nobody sees it any more and the page says why; it comes back with the file.
    let behind = opened().await["behind"].as_str().unwrap().to_owned();
    let hills = format!("/api/v1/files/{hills}");
    let (s, said) = send(&app, &ada, "DELETE", &hills, Value::Null).await;
    assert!(s.is_success(), "{said}");
    let (_, now) = send(&app, &bob, "GET", &page, Value::Null).await;
    assert_eq!(now["picture"]["gone"], json!(true));
    for (who, uri) in [(Some(&ada), format!("{picture}/{second}")), (None, behind)] {
        assert_eq!(look(&app, who, &uri).await.0, StatusCode::NOT_FOUND);
    }
    let (s, said) = send(&app, &ada, "POST", &format!("{hills}/restore"), Value::Null).await;
    assert!(s.is_success(), "{said}");
    let (_, now) = send(&app, &ada, "GET", &page, Value::Null).await;
    assert_eq!(now["picture"]["gone"], json!(false));

    // One that comes with Bragnan takes its place: there is no file, and the web app serves it to anyone.
    for wrong in [
        json!({ "ready": "../sea" }),
        json!({ "ready": "sea", "file_id": sea }),
    ] {
        let (s, v) = send(&app, &ada, "PUT", &picture, wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    let (s, now) = send(&app, &bob, "PUT", &picture, json!({ "ready": "sea" })).await;
    assert_eq!(s, StatusCode::OK, "{now}");
    let third = now["picture"]["id"].as_str().unwrap();
    assert_eq!(
        now["picture"],
        json!({ "id": third, "ready": "sea", "fit": "fill", "blurred": true, "veil": "light", "gone": false })
    );
    assert_eq!(
        look(&app, Some(&ada), &format!("{picture}/{third}")).await.0,
        StatusCode::NOT_FOUND
    );
    send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    let seen = opened().await;
    assert_eq!(
        (&seen["shown"]["picture"]["ready"], &seen["behind"]),
        (&json!("sea"), &Value::Null)
    );

    let (s, now) = send(&app, &ada, "DELETE", &picture, Value::Null).await;
    assert_eq!((s, &now["picture"]), (StatusCode::OK, &Value::Null));
}

/// What a value is worth, by its name, for who asks.
async fn worth(app: &Router, w: &Who, page: &str) -> serde_json::Map<String, Value> {
    let id = page.rsplit('/').next().unwrap();
    let (s, all) = send(app, w, "GET", &format!("/api/v1/values?page={id}"), Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{all}");
    let all = all.as_array().unwrap().iter();
    all.map(|v| (v["name"].as_str().unwrap().to_owned(), v["value"].clone()))
        .collect()
}

#[tokio::test]
async fn widgets_share_data_and_so_do_those_who_see_the_page() {
    let (app, ada, bob, home) = instance(true).await;
    let (page, table) = trip(&app, &ada, &home).await;
    let page_id = page.rsplit('/').next().unwrap().to_owned();
    const VALUES: &str = "/api/v1/values";
    let make = async |body: Value| send(&app, &ada, "POST", VALUES, body).await;

    let (s, people) = make(
        json!({ "label": "Number of travellers", "kind": "number", "value": 2,
                                   "shape": { "min": 1, "max": 8 } }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{people}");
    assert_eq!(people["name"], "number_of_travellers");
    let people_at = format!("{VALUES}/{}", people["id"].as_str().unwrap());
    // From the table, then from both.
    let of_table = json!({ "from": "table", "table_id": table, "field": "Price", "measure": "sum" });
    let (s, price) = make(json!({ "label": "Price", "kind": "number", "source": of_table })).await;
    assert_eq!(
        (s, &price["value"]),
        (StatusCode::CREATED, &json!(68.0)),
        "{price}"
    );
    let formula = |f: &str| json!({ "from": "formula", "formula": f });
    let (s, total) = make(
        json!({ "label": "Total", "kind": "number", "shape": { "unit": "€" },
                                  "source": formula("= price * number_of_travellers") }),
    )
    .await;
    assert_eq!(
        (s, &total["value"]),
        (StatusCode::CREATED, &json!(136.0)),
        "{total}"
    );
    let (_, secret) = make(json!({ "label": "Surprise", "kind": "text", "value": "A balloon" })).await;
    assert_eq!(secret["access"], "own");

    // What cannot be is refused, and says where.
    for (body, field, code) in [
        (json!({ "kind": "number" }), "label", "required"),
        (json!({ "label": "X", "kind": "choice" }), "choices", "required"),
        (
            json!({ "label": "X", "kind": "date", "value": "soon" }),
            "value",
            "invalid",
        ),
        (
            json!({ "label": "X", "kind": "number", "source": formula("nobody + 1") }),
            "formula",
            "value_unknown",
        ),
        (
            json!({ "label": "X", "kind": "number", "source": formula("1 +") }),
            "formula",
            "invalid",
        ),
        (
            json!({ "label": "X", "kind": "number",
                 "source": { "from": "table", "table_id": uuid::Uuid::now_v7() } }),
            "table_id",
            "invalid",
        ),
    ] {
        let (s, v) = make(body).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code)),
            "{v}"
        );
    }
    let total_at = format!("{VALUES}/{}", total["id"].as_str().unwrap());
    let round = json!({ "source": formula("total + 1") });
    let (s, v) = send(&app, &ada, "PATCH", &total_at, round).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("value_circle")),
        "{v}"
    );
    let (s, v) = send(&app, &ada, "PATCH", &people_at, json!({ "value": 9 })).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("out_of_range")),
        "{v}"
    );
    let (s, _) = send(&app, &ada, "DELETE", &people_at, Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT, "the total needs it");

    // A note names the total: whoever sees the page sees it and what it comes from, never the rest.
    let note = json!({ "kind": "note", "config": { "text": "It costs {{total}}" } });
    let (s, v) = send(&app, &ada, "POST", &format!("{page}/tiles"), note).await;
    assert!(s.is_success(), "{v}");
    let (_, who) = send(&app, &ada, "GET", &format!("{page}/shares"), Value::Null).await;
    let people_there = who["candidates"].as_array().unwrap();
    let bob_id = people_there.iter().find(|c| c["name"] == "Bob").unwrap()["user_id"].clone();
    let (s, _) = send(
        &app,
        &bob,
        "GET",
        &format!("{VALUES}?page={page_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let shares = format!("{page}/shares");
    send(&app, &ada, "PUT", &shares, json!({ "user_id": bob_id })).await;
    let seen = worth(&app, &bob, &page).await;
    assert_eq!(
        seen.keys().collect::<Vec<_>>(),
        ["number_of_travellers", "price", "total"],
        "{seen:?}"
    );
    assert_eq!(seen["total"], json!(136.0));
    let (_, mine) = send(&app, &bob, "GET", VALUES, Value::Null).await;
    assert_eq!(mine, json!([]), "they are hers");
    let (s, _) = send(&app, &bob, "PATCH", &people_at, json!({ "value": 3 })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Who may change the page changes what one is worth, and the rest follows; never what it is.
    send(
        &app,
        &ada,
        "PUT",
        &shares,
        json!({ "user_id": bob_id, "can_change": true }),
    )
    .await;
    let (s, v) = send(&app, &bob, "PATCH", &people_at, json!({ "value": 3 })).await;
    assert_eq!((s, &v["value"]), (StatusCode::OK, &json!(3)), "{v}");
    for wrong in [
        json!({ "label": "Mine" }),
        json!({ "source": formula("1") }),
        json!({ "everywhere": false }),
    ] {
        let (s, v) = send(&app, &bob, "PATCH", &people_at, wrong).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    }
    let (s, _) = send(&app, &bob, "DELETE", &people_at, Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(worth(&app, &ada, &page).await["total"], json!(204.0));

    // Visitors of the web see what the texts name, and nothing more.
    let (s, put) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let (_, v) = visit(&app, json!({ "slug": slug(&put) })).await;
    let shown = &v["page"]["shown"]["values"];
    assert_eq!(shown["total"]["value"], json!(204.0), "{v}");
    assert_eq!(shown.as_object().unwrap().len(), 1, "{shown}");
    assert!(!v.to_string().contains("balloon"));

    // A table shows the rows that go with a value, on the web too.
    let (_, kind) = make(json!({ "label": "Way", "kind": "text", "value": "Boat" })).await;
    let (_, now) = send(&app, &ada, "GET", &page, Value::Null).await;
    let tile = now["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["kind"] == "table")
        .unwrap();
    let at = format!("{page}/tiles/{}", tile["id"].as_str().unwrap());
    let by =
        json!({ "config": { "table_id": table, "where": [{ "field": "What", "value": kind["name"] }] } });
    let (s, v) = send(&app, &ada, "PATCH", &at, by).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, put) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    let (_, v) = visit(&app, json!({ "slug": slug(&put) })).await;
    let tiles = v["page"]["shown"]["tiles"].as_array().unwrap();
    let table_shown = tiles.iter().find(|t| t["kind"] == "table").unwrap();
    assert_eq!(table_shown["config"]["table"]["total"], 0, "{v}");

    // On chosen pages only.
    let secret_at = format!("{VALUES}/{}", secret["id"].as_str().unwrap());
    assert!(worth(&app, &ada, &page).await.contains_key("surprise"));
    send(
        &app,
        &ada,
        "PATCH",
        &secret_at,
        json!({ "everywhere": false, "pages": [] }),
    )
    .await;
    assert!(!worth(&app, &ada, &page).await.contains_key("surprise"));
    let (s, v) = send(&app, &ada, "PATCH", &secret_at, json!({ "pages": [page_id] })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(worth(&app, &ada, &page).await.contains_key("surprise"));

    // Taken back, nothing is seen any more.
    let (_, v) = send(&app, &ada, "GET", &shares, Value::Null).await;
    let share = v["shares"][0]["id"].as_str().unwrap();
    send(&app, &ada, "DELETE", &format!("{shares}/{share}"), Value::Null).await;
    let (s, _) = send(&app, &bob, "PATCH", &people_at, json!({ "value": 4 })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

/// The only widget of this kind on a page, as this person sees it.
async fn widget(app: &Router, w: &Who, page: &str, kind: &str) -> Value {
    let (s, v) = send(app, w, "GET", page, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let tiles = v["tiles"].as_array().unwrap();
    tiles
        .iter()
        .find(|t| t["kind"] == kind)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn people_tick_the_same_list_and_vote_each_for_themselves() {
    let (app, ada, bob, home) = instance(true).await;
    let (page, _) = trip(&app, &ada, &home).await;
    let tiles = format!("{page}/tiles");
    let put = async |body: Value| send(&app, &ada, "POST", &tiles, body).await;

    // What cannot be is refused, and says where.
    for (kind, config, field, code) in [
        ("map", json!({}), "places", "required"),
        (
            "map",
            json!({ "places": [{ "name": "Nowhere" }] }),
            "places",
            "invalid",
        ),
        ("map", json!({ "me": true, "way": "swim" }), "way", "invalid"),
        (
            "poll",
            json!({ "text": "When?", "items": ["May"] }),
            "items",
            "required",
        ),
        ("poll", json!({ "items": ["May", "June"] }), "text", "required"),
        ("buttons", json!({ "buttons": [] }), "buttons", "required"),
        (
            "buttons",
            json!({ "buttons": [{ "name": "Go", "act": "delete" }] }),
            "buttons",
            "invalid",
        ),
        ("album", json!({}), "folder_id", "required"),
        ("timeline", json!({}), "steps", "required"),
        (
            "timeline",
            json!({ "steps": [{ "text": "Train", "day": "soon" }] }),
            "steps",
            "invalid",
        ),
    ] {
        let (s, v) = put(json!({ "kind": kind, "config": config })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{kind}: {v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code)),
            "{kind}: {v}"
        );
    }
    for tile in [
        json!({ "kind": "checklist", "config": { "items": ["Passports", "Shoes"] } }),
        json!({ "kind": "poll", "config": { "text": "When?", "items": ["May", "June"] } }),
        json!({ "kind": "map", "config": { "me": true, "way": "walk",
                "places": [{ "name": "Tower", "lat": 38.69, "lon": -9.21, "day": "2027-05-01" }] } }),
        json!({ "kind": "buttons", "config": { "buttons": [{ "name": "Ask", "act": "ask", "text": "What to pack?" }] } }),
    ] {
        let (s, v) = put(tile).await;
        assert!(s.is_success(), "{v}");
    }
    let list = widget(&app, &ada, &page, "checklist").await;
    let poll = widget(&app, &ada, &page, "poll").await;
    let list_at = format!("{tiles}/{}/items", list["id"].as_str().unwrap());
    let poll_at = format!("{tiles}/{}/items", poll["id"].as_str().unwrap());
    let line = |tile: &Value, i: usize| tile["config"]["items"][i]["id"].clone();
    let (passports, shoes) = (line(&list, 0), line(&list, 1));
    let (may, june) = (line(&poll, 0), line(&poll, 1));
    let tick = json!({ "item": passports, "on": true });

    // Nobody but her, until the page is shared; then he votes, and does not tick.
    let (s, _) = send(&app, &bob, "PATCH", &list_at, tick.clone()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, who) = send(&app, &ada, "GET", &format!("{page}/shares"), Value::Null).await;
    let there = who["candidates"].as_array().unwrap();
    let bob_id = there.iter().find(|c| c["name"] == "Bob").unwrap()["user_id"].clone();
    let shares = format!("{page}/shares");
    send(&app, &ada, "PUT", &shares, json!({ "user_id": bob_id })).await;
    let (s, v) = send(&app, &bob, "PATCH", &list_at, tick.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    for (w, choice) in [(&ada, &may), (&bob, &may), (&bob, &june)] {
        let (s, v) = send(&app, w, "PATCH", &poll_at, json!({ "item": choice, "on": true })).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    // His last vote took the place of the first; hers is still there.
    let marks = widget(&app, &ada, &page, "poll").await["marks"].clone();
    assert_eq!(
        marks,
        json!([{ "item": may, "by": null }, { "item": june, "by": "Bob" }])
    );
    // What is written of the page itself is still not his.
    let (s, _) = send(&app, &bob, "PATCH", &poll_at, json!({ "add": "July" })).await;
    assert!(!s.is_success());

    // Both tick, and what one did the other keeps.
    let change = json!({ "user_id": bob_id, "can_change": true });
    send(&app, &ada, "PUT", &shares, change).await;
    for (w, item) in [(&ada, &passports), (&bob, &shoes), (&bob, &passports)] {
        let (s, v) = send(&app, w, "PATCH", &list_at, json!({ "item": item, "on": true })).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let marks = widget(&app, &bob, &page, "checklist").await["marks"].clone();
    assert_eq!(
        marks,
        json!([{ "item": passports, "by": "Ada" }, { "item": shoes, "by": null }]),
        "ticked once, by the first"
    );
    let (s, v) = send(&app, &bob, "PATCH", &list_at, json!({ "add": "  Sun   cream " })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let now = widget(&app, &ada, &page, "checklist").await;
    assert_eq!(now["config"]["items"][2]["text"], "Sun cream");

    // A line whose words change stays ticked; one that goes takes its tick with it.
    let config = json!({ "items": [{ "id": passports, "text": "Both passports" }] });
    let at = format!("{tiles}/{}", list["id"].as_str().unwrap());
    let (s, v) = send(&app, &ada, "PATCH", &at, json!({ "config": config })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let now = widget(&app, &ada, &page, "checklist").await;
    assert_eq!(now["marks"], json!([{ "item": passports, "by": null }]));

    // On the web: the list with what is ticked and never by whom, the map without a position, no poll nor button.
    let (s, put) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let (_, v) = visit(&app, json!({ "slug": slug(&put) })).await;
    let shown = v["page"]["shown"]["tiles"].as_array().unwrap();
    let of = |kind: &str| shown.iter().find(|t| t["kind"] == kind);
    assert_eq!(of("checklist").unwrap()["config"]["done"], json!([passports]));
    assert_eq!(of("map").unwrap()["config"]["me"], Value::Null);
    assert!(of("poll").is_none() && of("buttons").is_none(), "{v}");
    assert!(!v.to_string().contains("Bob"), "{v}");
}

/// The words of the notes of a page, and its name.
async fn notes(app: &Router, w: &Who, page: &str) -> (String, Vec<String>) {
    let (_, now) = send(app, w, "GET", &format!("/api/v1/pages/{page}"), Value::Null).await;
    let tiles = now["tiles"].as_array().unwrap();
    let mut words: Vec<String> = tiles
        .iter()
        .filter_map(|t| t["config"]["text"].as_str().map(str::to_owned))
        .collect();
    words.sort();
    (now["name"].as_str().unwrap().to_owned(), words)
}

#[tokio::test]
async fn a_page_goes_back_to_what_it_was_and_forth_again() {
    let (app, ada, bob, home, db) = instance_and_db(true).await;
    let (_, made) = send(&app, &ada, "POST", "/api/v1/pages", json!({ "name": "Garden" })).await;
    let page = made["id"].as_str().unwrap().to_owned();
    let at = format!("/api/v1/pages/{page}");
    let versions = format!("{at}/versions");
    let add = |body: Value| {
        send(
            &app,
            &ada,
            "POST",
            Box::leak(format!("{at}/tiles").into_boxed_str()),
            body,
        )
    };
    // What was done long enough ago is a change of its own.
    let later = || async {
        sqlx::query("UPDATE page_versions SET changed_at = changed_at - interval '1 hour', created_at = created_at - interval '1 hour'")
            .execute(db.system())
            .await
            .unwrap();
    };

    let (s, _) = add(json!({ "kind": "note", "config": { "text": "Seeds" } })).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, now) =
        add(json!({ "kind": "checklist", "config": { "items": [{ "id": "a1", "text": "Water" }] } })).await;
    let list = now["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["kind"] == "checklist")
        .unwrap();
    let list = list["id"].as_str().unwrap().to_owned();
    let tick = format!("{at}/tiles/{list}/items");
    let (s, _) = send(&app, &ada, "PATCH", &tick, json!({ "item": "a1", "on": true })).await;
    assert_eq!(s, StatusCode::OK);
    let (_, all) = send(&app, &ada, "GET", &versions, Value::Null).await;
    assert_eq!(all.as_array().unwrap().len(), 1, "done in one go: {all}");
    assert_eq!(all[0]["change"]["added"], 2);
    assert_eq!(
        (&all[0]["by"], &all[0]["by_agent"]),
        (&Value::Null, &json!(false))
    );

    later().await;
    let (s, _) = send(&app, &ada, "DELETE", &format!("{at}/tiles/{list}"), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    send(
        &app,
        &ada,
        "PATCH",
        &at,
        json!({ "name": "Allotment", "colour": "green" }),
    )
    .await;
    let (_, all) = send(&app, &ada, "GET", &versions, Value::Null).await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let change = json!({ "added": 0, "removed": 1, "changed": 0, "moved": 0, "looks": true });
    assert_eq!(all[0]["change"], change);

    // Back: the list is there again with what was ticked in it, under the same id.
    let back = |v: &Value| format!("{versions}/{}/restore", v["id"].as_str().unwrap());
    let (s, now) = send(&app, &ada, "POST", &back(&all[0]), Value::Null).await;
    assert_eq!(
        (s, &now["name"], &now["colour"]),
        (StatusCode::OK, &json!("Garden"), &Value::Null),
        "{now}"
    );
    let again = now["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == *list)
        .unwrap();
    assert_eq!(again["marks"][0]["item"], "a1", "{again}");

    // And forth: what it was until then is a version too.
    let (_, all) = send(&app, &ada, "GET", &versions, Value::Null).await;
    assert_eq!(
        (all.as_array().unwrap().len(), &all[0]["going_back"]),
        (3, &json!(true))
    );
    let (_, now) = send(&app, &ada, "POST", &back(&all[0]), Value::Null).await;
    assert_eq!(
        (&now["name"], now["tiles"].as_array().unwrap().len()),
        (&json!("Allotment"), 1)
    );

    // Bob, who may change it, takes back what he did, and does not read what it was before.
    let share = json!({ "workspace_id": home, "can_change": true });
    let (s, told) = send(&app, &ada, "PUT", &format!("{at}/shares"), share).await;
    assert!(s.is_success(), "{told}");
    let (_, all) = send(&app, &bob, "GET", &versions, Value::Null).await;
    assert_eq!(all, json!([]));
    let (_, hers) = send(&app, &ada, "GET", &versions, Value::Null).await;
    let (s, _) = send(&app, &bob, "POST", &back(&hers[0]), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = send(&app, &bob, "PATCH", &at, json!({ "name": "Bob's garden" })).await;
    assert_eq!(s, StatusCode::OK);
    let (_, his) = send(&app, &bob, "GET", &versions, Value::Null).await;
    assert_eq!(his.as_array().unwrap().len(), 1);
    let (s, _) = send(&app, &bob, "POST", &back(&his[0]), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        notes(&app, &ada, &page).await,
        ("Allotment".into(), vec!["Seeds".into()])
    );

    // A page keeps so many, and none for ever.
    for n in 0..35 {
        later().await;
        send(&app, &ada, "PATCH", &at, json!({ "name": format!("Garden {n}") })).await;
    }
    let (_, all) = send(&app, &ada, "GET", &versions, Value::Null).await;
    assert_eq!(all.as_array().unwrap().len(), 30);
    let oldest = &all[29];
    let (s, now) = send(&app, &ada, "POST", &back(oldest), Value::Null).await;
    assert_eq!((s, &now["name"]), (StatusCode::OK, &oldest["name"]));
    sqlx::query("UPDATE page_versions SET changed_at = now() - interval '91 days'")
        .execute(db.system())
        .await
        .unwrap();
    assert!(bragnan_pages::history::sweep(&db).await.unwrap() >= 30);
    let (_, all) = send(&app, &ada, "GET", &versions, Value::Null).await;
    assert_eq!(all, json!([]));
}

#[tokio::test]
async fn a_timeline_shows_the_rows_of_a_table_and_its_visitors_only_the_steps() {
    let (app, ada, _, _) = instance(true).await;
    let day = |by: i64| (time::OffsetDateTime::now_utc().date() + time::Duration::days(by)).to_string();
    let table = json!({ "name": "Secret plan", "fields": [
        { "name": "What", "kind": "text" },
        { "name": "Due", "kind": "date" },
        { "name": "Why", "kind": "long_text" },
        { "name": "Cost", "kind": "number" },
    ] });
    let (s, table) = send(&app, &ada, "POST", "/api/v1/tables", table).await;
    assert_eq!(s, StatusCode::CREATED, "{table}");
    let id = table["id"].as_str().unwrap();
    let rows = json!({ "rows": [
        { "cells": { "What": "Roof", "Due": day(20), "Why": "Before the rain", "Cost": 4321 } },
        { "cells": { "What": "Gutters", "Due": day(5) } },
        { "cells": { "What": "Survey", "Due": day(-9) } },
        { "cells": { "What": "Someday" } },
    ] });
    let (s, v) = send(&app, &ada, "POST", &format!("/api/v1/tables/{id}/rows"), rows).await;
    assert!(s.is_success(), "{v}");
    let (_, page) = send(&app, &ada, "POST", PAGES, json!({ "name": "House" })).await;
    let page = format!("{PAGES}/{}", page["id"].as_str().unwrap());
    let put = async |config: Value| {
        let body = json!({ "kind": "timeline", "config": config });
        send(&app, &ada, "POST", &format!("{page}/tiles"), body).await
    };

    // The day is a column with a date, and what is read is in words.
    for (config, field, code) in [
        (json!({ "table_id": id }), "day_field", "required"),
        (
            json!({ "table_id": id, "day_field": "What" }),
            "day_field",
            "invalid",
        ),
        (
            json!({ "table_id": id, "day_field": "Due", "note_field": "Cost" }),
            "note_field",
            "invalid",
        ),
    ] {
        let (s, v) = put(config).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code)),
            "{v}"
        );
    }
    let (s, v) = put(json!({ "table_id": id, "day_field": "Due", "note_field": "Why",
            "steps": [{ "day": day(1), "time": "9:30", "text": " Call the roofer " }] }))
    .await;
    assert!(s.is_success(), "{v}");
    let config = widget(&app, &ada, &page, "timeline").await["config"].clone();
    let key = |name: &str| {
        let fields = table["fields"].as_array().unwrap();
        fields.iter().find(|f| f["name"] == name).unwrap()["key"].clone()
    };
    assert_eq!(
        (&config["day_field"], &config["note_field"]),
        (&key("Due"), &key("Why"))
    );
    assert_eq!(
        config["steps"],
        json!([{ "day": day(1), "time": "09:30", "text": "Call the roofer" }])
    );

    // On the web: the steps, the closest to come first, then what is behind, and nothing else of the table.
    let (s, put) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let (_, v) = visit(&app, json!({ "slug": slug(&put) })).await;
    assert_eq!(
        v["page"]["shown"]["tiles"][0]["config"],
        json!({ "steps": [
            { "day": day(1), "time": "09:30", "text": "Call the roofer" },
            { "at": day(5), "text": "Gutters" },
            { "at": day(20), "text": "Roof", "note": "Before the rain" },
            { "at": day(-9), "text": "Survey" },
        ] })
    );
    let said = v.to_string();
    assert!(
        !said.contains(id) && !said.contains("Secret plan") && !said.contains("4321"),
        "{said}"
    );
}

#[tokio::test]
async fn a_chart_counts_a_table_a_media_is_a_file_or_a_site_and_a_calendar_stays_off_the_web() {
    let (app, ada, _, _) = instance(true).await;
    let table = json!({ "name": "Secret plan", "fields": [
        { "name": "Company", "kind": "text" },
        { "name": "Price", "kind": "number" },
        { "name": "Why", "kind": "long_text" },
    ] });
    let (s, table) = send(&app, &ada, "POST", "/api/v1/tables", table).await;
    assert_eq!(s, StatusCode::CREATED, "{table}");
    let id = table["id"].as_str().unwrap();
    let rows = json!({ "rows": [
        { "cells": { "Company": "North", "Price": 40, "Why": "Only for us" } },
        { "cells": { "Company": "North", "Price": 2 } },
        { "cells": { "Company": "South", "Price": 7 } },
    ] });
    let (s, v) = send(&app, &ada, "POST", &format!("/api/v1/tables/{id}/rows"), rows).await;
    assert!(s.is_success(), "{v}");
    let picture = photo(&app, &ada, "roof.png", 120).await;
    let object = brought(&app, &ada, "shed.glb", b"glTF\x02\x00\x00\x00".to_vec()).await;
    let drawn = brought(&app, &ada, "walk.scene.json", br#"{ "bodies": [] }"#.to_vec()).await;
    let (_, page) = send(&app, &ada, "POST", PAGES, json!({ "name": "House" })).await;
    let page = format!("{PAGES}/{}", page["id"].as_str().unwrap());
    let put = async |kind: &str, config: Value| {
        let body = json!({ "kind": kind, "config": config });
        send(&app, &ada, "POST", &format!("{page}/tiles"), body).await
    };

    for (kind, config, field, code) in [
        ("chart", json!({}), "table_id", "required"),
        (
            "chart",
            json!({ "table_id": id, "chart": "cake" }),
            "chart",
            "invalid",
        ),
        // Long words are nothing to count by, and words nothing to add up.
        (
            "chart",
            json!({ "table_id": id, "group_by": "Why" }),
            "group_by",
            "invalid",
        ),
        (
            "chart",
            json!({ "table_id": id, "measure": { "field": "Company", "measure": "sum" } }),
            "measure",
            "invalid",
        ),
        // The second column is another one, and points need two columns of numbers.
        (
            "chart",
            json!({ "table_id": id, "chart": "stacked", "group_by": "Company", "split_by": "Company" }),
            "split_by",
            "invalid",
        ),
        (
            "chart",
            json!({ "table_id": id, "chart": "scatter" }),
            "against",
            "required",
        ),
        ("site", json!({}), "url", "required"),
        ("site", json!({ "url": "javascript:alert(1)" }), "url", "invalid"),
        ("html", json!({ "html": " " }), "html", "required"),
        ("html", json!({ "html": "é".repeat(30_001) }), "html", "too_long"),
        ("media", json!({}), "url", "required"),
        ("media", json!({ "url": "javascript:alert(1)" }), "url", "invalid"),
        (
            "media",
            json!({ "url": "https://me:secret@video.example/1" }),
            "url",
            "invalid",
        ),
        // A picture has nothing to play.
        ("media", json!({ "file_id": picture }), "file_id", "invalid"),
        // Nor anything to turn around.
        ("scene", json!({}), "file_id", "required"),
        ("scene", json!({ "file_id": picture }), "file_id", "invalid"),
        ("timeline", json!({ "calendar": false }), "steps", "required"),
    ] {
        let (s, v) = put(kind, config).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{kind}: {v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code)),
            "{kind}: {v}"
        );
    }

    let measure = json!({ "field": "Price", "measure": "sum" });
    for (kind, config) in [
        (
            "chart",
            json!({ "table_id": id, "group_by": "Company", "measure": measure }),
        ),
        ("media", json!({ "url": "https://video.example/watch/1" })),
        (
            "site",
            json!({ "url": "https://status.example/", "outside": true }),
        ),
        ("html", json!({ "html": "<b>Mine</b>", "outside": false })),
        ("timeline", json!({ "calendar": true })),
        ("scene", json!({ "file_id": object })),
        ("scene", json!({ "file_id": drawn })),
    ] {
        let (s, v) = put(kind, config).await;
        assert!(s.is_success(), "{kind}: {v}");
    }

    // On the web: what the chart counts, and neither the other columns, the media, nor the calendar.
    let (s, put) = send(&app, &ada, "PUT", &format!("{page}/public"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{put}");
    let (_, v) = visit(&app, json!({ "slug": slug(&put) })).await;
    let shown = v["page"]["shown"]["tiles"].as_array().unwrap();
    assert_eq!(shown.len(), 1, "{v}");
    let mut counted: Vec<(String, f64)> = shown[0]["config"]["table"]["summary"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["value"].as_str().unwrap().to_owned(),
                g["measures"][0].as_f64().unwrap(),
            )
        })
        .collect();
    counted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(counted, [("North".to_owned(), 42.0), ("South".to_owned(), 7.0)]);
    let said = v.to_string();
    assert!(
        !["Only for us", "video.example", "status.example", "Mine"]
            .iter()
            .any(|kept| said.contains(kept)),
        "{said}"
    );
}
