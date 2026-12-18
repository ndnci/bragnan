//! Serves a local app catalog from the packages in a folder, to look at the Apps screen on a
//! development computer (ADR-0065). Never part of a release.
//!
//! ```sh
//! cargo run -p bragnan-apps --features fake-registry --example fake_registry -- <folder> [port]
//! ```
//!
//! It prints the two settings to give the API: `BRAGNAN_APP_REGISTRY_URL` and
//! `BRAGNAN_APP_REGISTRY_PUBLIC_KEY`. The packages must be signed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bragnan_apps::fake_registry::FakeRegistry;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("a folder of .bragnan packages");
    let port: u16 = args.next().map_or(0, |p| p.parse().expect("a port number"));
    let mut packages = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("a readable folder") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "bragnan") {
            packages.push(std::fs::read(path).unwrap());
        }
    }
    let fake = FakeRegistry::start_on(([127, 0, 0, 1], port).into(), packages).await;
    println!("BRAGNAN_APP_REGISTRY_URL={}", fake.url);
    println!("BRAGNAN_APP_REGISTRY_PUBLIC_KEY={}", fake.public_key);
    tokio::signal::ctrl_c().await.unwrap();
}
