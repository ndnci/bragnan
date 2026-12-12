//! The JavaScript example app (examples/apps/shopping) packages, passes the checks and works,
//! with no build step (ADR-0046).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use bragnan_apps::package;
use bragnan_apps::runtime::{BoxFuture, HttpRequest, HttpResponse, Runtime, Services};
use bragnan_apps::store::AppDb;
use serde_json::{Value, json};
use zeroize::Zeroizing;

struct Nothing;

impl Services for Nothing {
    fn fetch(&self, _req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        Box::pin(async { Err("no network in this test".to_string()) })
    }
    fn secret(&self, _name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        Box::pin(async { None })
    }
    fn notify(&self, _title: String, _body: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn the_shopping_list_runs_from_its_script() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/apps/shopping");
    let (_, pkg) = package::build(&dir, None).unwrap();
    assert_eq!(pkg.manifest.script.as_deref(), Some("app.js"));
    let rt = Runtime::new().unwrap();
    let app = rt.verify(&pkg).await.unwrap();

    let root = std::env::temp_dir().join(format!("bragnan-js-example-{}", std::process::id()));
    let db = AppDb::new(&root, "tenant-1", "user-1", &pkg.manifest.id, 2).unwrap();
    let migrations = pkg
        .manifest
        .migrations
        .iter()
        .map(|m| {
            (
                m.clone(),
                String::from_utf8(pkg.file(m).unwrap().to_vec()).unwrap(),
            )
        })
        .collect();
    db.migrate(migrations).await.unwrap();

    let services: Arc<dyn Services> = Arc::new(Nothing);
    let call = async |tool: &str, args: Value| {
        let out = rt
            .call(&app, services.clone(), Some(db.clone()), tool, args)
            .await;
        out.result.expect("the tool works")
    };
    let items = json!({"items": [{"name": "Oat milk", "quantity": "2 L"}, {"name": "Bread"}]});
    let added = call("add_items", items).await;
    assert_eq!(added.summary, "Added 2 item(s); 2 item(s) left to buy");
    let ticked = call("tick_items", json!({"names": ["bread", "Cheese"]})).await;
    let ticked: Value = serde_json::from_str(&ticked.content).unwrap();
    assert_eq!(ticked["notOnTheList"], json!(["Cheese"]));
    let listed = call("list_items", json!({})).await;
    assert_eq!(listed.summary, "1 item(s) left to buy");
    let listed: Value = serde_json::from_str(&listed.content).unwrap();
    assert_eq!(
        listed[0],
        json!({"name": "Oat milk", "quantity": "2 L", "done": 0})
    );
    assert_eq!(listed[1]["done"], 1);
    let cleared = call("clear_ticked", json!({})).await;
    assert_eq!(cleared.summary, "Removed 1 ticked item(s)");

    let out = rt
        .call(
            &app,
            services,
            Some(db),
            "add_items",
            json!({"items": [{"name": " "}]}),
        )
        .await;
    assert_eq!(out.result.unwrap_err().to_string(), "an item needs a name");
    std::fs::remove_dir_all(root).unwrap();
}
