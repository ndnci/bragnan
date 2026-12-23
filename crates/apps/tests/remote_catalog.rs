//! The app catalog client against a local catalog that follows the contract
//! (docs/architecture/registry-api.md): search, app pages, verified downloads, pictures, signed
//! publishing and its review.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_apps::{
    fake_registry::FakeRegistry,
    package,
    remote::{Catalog, InstanceSigner, RemoteError, Search},
};
use bragnan_core::config::RegistrySource;
use serde_json::json;

/// A signed schema 2 package of a small app.
pub fn package(id: &str, version: &str, categories: &[&str], key: &str) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("bragnan-remote-{id}-{version}-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("screenshots")).unwrap();
    let manifest = json!({
        "schema": 2, "kind": "app", "id": id, "version": version, "api": "^1", "bragnan": ">=0.1",
        "categories": categories,
        "name": {"en": format!("App {id}")},
        "description": {"en": "Keeps a list of things."},
        "author": {"name": "Example", "url": "https://example.org"},
        "license": "MIT", "icon": "icon.svg", "cover": "cover.png", "changelog": "CHANGELOG.md",
        "screenshots": ["screenshots/list.png"]
    });
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    std::fs::write(dir.join("icon.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(dir.join("cover.png"), b"\x89PNG\r\n\x1a\ncover").unwrap();
    std::fs::write(dir.join("screenshots/list.png"), b"\x89PNG\r\n\x1a\nshot").unwrap();
    std::fs::write(dir.join("README.md"), "# Lists\n\nKeeps a list of things.\n").unwrap();
    std::fs::write(
        dir.join("CHANGELOG.md"),
        format!("## {version}\n\n- Notes of {version}\n"),
    )
    .unwrap();
    let (bytes, _) = package::build(&dir, Some(key)).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    bytes
}

fn source(fake: &FakeRegistry) -> RegistrySource {
    RegistrySource {
        url: fake.url.clone(),
        public_key: fake.public_key.clone(),
    }
}

#[tokio::test]
async fn search_pages_downloads_and_pictures() {
    let key = package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![
        package("org.example.lists", "1.0.0", &["productivity"], &key),
        package("org.example.lists", "1.1.0", &["productivity"], &key),
        package("org.example.budget", "2.0.0", &["finance", "data"], &key),
    ])
    .await;
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };

    let all = catalog.search(&Search::default()).await.unwrap();
    assert_eq!(all.total, 2);
    let finance = catalog
        .search(&Search {
            category: Some("finance".into()),
            ..Search::default()
        })
        .await
        .unwrap();
    assert_eq!(finance.items.len(), 1);
    assert_eq!(finance.items[0].id, "org.example.budget");
    let found = catalog
        .search(&Search {
            query: "LISTS".into(),
            ..Search::default()
        })
        .await
        .unwrap();
    assert_eq!(found.items[0].latest.version, "1.1.0");

    let known = catalog
        .search(&Search {
            ids: vec!["org.example.budget".into(), "org.example.gone".into()],
            ..Search::default()
        })
        .await
        .unwrap();
    assert_eq!(known.items.len(), 1);
    assert_eq!(known.items[0].latest.version, "2.0.0");

    let page = catalog.app("org.example.lists").await.unwrap();
    assert!(page.readme.starts_with("# Lists"));
    assert_eq!(page.versions.len(), 2);
    assert_eq!(page.versions[0].version, "1.1.0", "newest first");
    assert_eq!(page.versions[0].changelog, "- Notes of 1.1.0");
    assert_eq!(page.newest_compatible().unwrap().version, "1.1.0");
    assert_eq!(page.screenshots.len(), 1);

    let (bytes, pkg) = catalog.download(&page, "1.0.0").await.unwrap();
    assert_eq!(pkg.manifest.version, "1.0.0");
    assert_eq!(bytes.len() as u64, page.versions[1].size);

    let (picture, kind) = catalog.media(page.cover.as_deref().unwrap()).await.unwrap();
    assert_eq!(kind, "image/png");
    assert!(picture.ends_with(b"cover"));
    assert_eq!(
        catalog.media("https://elsewhere.example/x.png").await,
        Err(RemoteError::NotFound)
    );
    assert_eq!(catalog.app("org.example.none").await, Err(RemoteError::NotFound));
}

#[tokio::test]
async fn only_what_the_catalog_attests_is_installed() {
    let key = package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![package("org.example.lists", "1.0.0", &["data"], &key)]).await;

    // Another key than the catalog's: nothing it lists is trusted.
    let (_, wrong) = package::generate_key().unwrap();
    let other = RegistrySource {
        url: fake.url.clone(),
        public_key: wrong,
    };
    let catalog = Catalog {
        source: &other,
        production: false,
    };
    let page = catalog.app("org.example.lists").await.unwrap();
    assert_eq!(
        catalog.download(&page, "1.0.0").await.unwrap_err(),
        RemoteError::BadSignature
    );

    // The right key, but the catalog's signature is spoiled.
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };
    fake.spoil("org.example.lists");
    let page = catalog.app("org.example.lists").await.unwrap();
    assert_eq!(
        catalog.download(&page, "1.0.0").await.unwrap_err(),
        RemoteError::BadSignature
    );

    // A page that lists another checksum than the bytes served.
    let fake = FakeRegistry::start(vec![package("org.example.lists", "1.0.0", &["data"], &key)]).await;
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };
    let mut page = catalog.app("org.example.lists").await.unwrap();
    page.versions[0].size += 1;
    assert!(matches!(
        catalog.download(&page, "1.0.0").await.unwrap_err(),
        RemoteError::BadSignature | RemoteError::Mismatch
    ));

    // Production refuses a catalog on a private address.
    let strict = Catalog {
        source: &src,
        production: true,
    };
    assert_eq!(
        strict.search(&Search::default()).await.unwrap_err(),
        RemoteError::Unreachable
    );
}

#[tokio::test]
async fn publishing_is_signed_by_the_instance_and_reviewed() {
    let fake = FakeRegistry::start(vec![]).await;
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };
    let (pkcs8, _) = package::generate_key().unwrap();
    let instance = Ed25519KeyPair::from_pkcs8(&STANDARD.decode(pkcs8.as_str()).unwrap()).unwrap();
    let sign = |m: &[u8]| instance.sign(m).as_ref().to_vec();
    let signer = InstanceSigner {
        public_key: instance.public_key().as_ref(),
        sign: &sign,
    };
    let publisher = package::generate_key().unwrap().0;
    let bytes = package("org.example.notes", "1.0.0", &["writing"], &publisher);
    let p = catalog
        .publish(&signer, &bytes, "Notes for the reviewers", None)
        .await
        .unwrap();
    assert_eq!(
        (p.status.as_str(), p.app_id.as_str()),
        ("pending", "org.example.notes")
    );
    let received = fake.publications();
    assert_eq!(received[&p.id].notes, "Notes for the reviewers");

    fake.decide(&p.id, false, Some("The screenshots show another app."));
    let now = catalog.publication(&signer, &p.id).await.unwrap();
    assert_eq!(now.status, "refused");
    assert_eq!(now.reason.as_deref(), Some("The screenshots show another app."));

    // Another instance cannot read it.
    let (other_pkcs8, _) = package::generate_key().unwrap();
    let other = Ed25519KeyPair::from_pkcs8(&STANDARD.decode(other_pkcs8.as_str()).unwrap()).unwrap();
    let sign_other = |m: &[u8]| other.sign(m).as_ref().to_vec();
    let stranger = InstanceSigner {
        public_key: other.public_key().as_ref(),
        sign: &sign_other,
    };
    assert_eq!(
        catalog.publication(&stranger, &p.id).await.unwrap_err(),
        RemoteError::NotFound
    );

    // A forged signature is refused, and so is a package the catalog would not list.
    let forge = |_: &[u8]| vec![0u8; 64];
    let forged = InstanceSigner {
        public_key: instance.public_key().as_ref(),
        sign: &forge,
    };
    assert!(matches!(
        catalog.publish(&forged, &bytes, "", None).await.unwrap_err(),
        RemoteError::Refused(_)
    ));
    let unsigned = {
        let dir = std::env::temp_dir().join(format!("bragnan-remote-unsigned-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        for i in 0..a.len() {
            let mut f = a.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            if name.starts_with("META/") {
                continue;
            }
            let path = dir.join(&name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut out).unwrap();
            std::fs::write(path, out).unwrap();
        }
        let b = package::build(&dir, None).unwrap().0;
        std::fs::remove_dir_all(dir).unwrap();
        b
    };
    let err = catalog.publish(&signer, &unsigned, "", None).await.unwrap_err();
    assert!(
        matches!(&err, RemoteError::Refused(r) if r.contains("signed")),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_read_that_fails_is_made_once_more_and_never_called_missing() {
    let key = package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![package("org.example.lists", "1.0.0", &["data"], &key)]).await;
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };

    fake.down_for(1);
    assert!(catalog.app("org.example.lists").await.is_ok());
    assert_eq!(fake.take_seen().len(), 2);

    // Down for longer: two tries, no more, and "cannot be reached" rather than "not there".
    fake.down_for(2);
    assert_eq!(
        catalog.app("org.example.lists").await.unwrap_err(),
        RemoteError::Unreachable
    );
    assert_eq!(fake.take_seen().len(), 2);

    // What the catalog does not have is asked for once.
    assert_eq!(
        catalog.app("org.example.none").await.unwrap_err(),
        RemoteError::NotFound
    );
    assert_eq!(fake.take_seen().len(), 1);

    // Sending is never repeated: the catalog may have received it.
    let (pkcs8, _) = package::generate_key().unwrap();
    let instance = Ed25519KeyPair::from_pkcs8(&STANDARD.decode(pkcs8.as_str()).unwrap()).unwrap();
    let sign = |m: &[u8]| instance.sign(m).as_ref().to_vec();
    let signer = InstanceSigner {
        public_key: instance.public_key().as_ref(),
        sign: &sign,
    };
    let bytes = package("org.example.notes", "1.0.0", &["writing"], &key);
    fake.down_for(1);
    assert_eq!(
        catalog.publish(&signer, &bytes, "", None).await.unwrap_err(),
        RemoteError::Unreachable
    );
    assert_eq!(fake.take_seen().len(), 1);
    assert!(fake.publications().is_empty());
}

#[tokio::test]
async fn pictures_are_asked_for_a_few_at_a_time_then_kept() {
    let key = package::generate_key().unwrap().0;
    let ids: Vec<String> = (0..12).map(|n| format!("org.example.app{n}")).collect();
    let fake = FakeRegistry::start(
        ids.iter()
            .map(|id| package(id, "1.0.0", &["data"], &key))
            .collect(),
    )
    .await;
    let src = source(&fake);
    let catalog = Catalog {
        source: &src,
        production: false,
    };
    let mut covers = Vec::new();
    for id in &ids {
        covers.push(catalog.app(id).await.unwrap().cover.unwrap());
    }
    fake.take_seen();

    let all = futures_util::future::join_all(covers.iter().map(|c| catalog.media(c))).await;
    assert!(all.iter().all(Result::is_ok));
    assert_eq!(fake.take_seen().len(), 12);
    assert_eq!(fake.pictures_at_once(), 4);

    // Even while the catalog is down.
    fake.down_for(100);
    for c in &covers {
        assert!(catalog.media(c).await.is_ok());
    }
    assert_eq!(fake.take_seen(), Vec::<String>::new());
}
