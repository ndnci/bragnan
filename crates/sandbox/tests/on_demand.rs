//! The app build image on demand (ADR-0045), against the real container engine: the controller
//! pulls it when app builds are turned on, removes it when they are turned off, and refuses
//! builds until it is there. Needs Docker; uses copies of the runtime image under unique names,
//! and a name no registry has, so nothing is downloaded.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::Image;
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::images::{ImageState, ImageStatus, Made, OnDemandImage};
use bragnan_sandbox::testing::{controller_on_demand, copy_of_runtime, image};
use bragnan_sandbox::{Language, RunRequest};

fn build() -> RunRequest {
    RunRequest {
        language: Language::App,
        code: "pub fn x() {}".into(),
        files: Vec::new(),
        timeout_secs: Some(20),
        network: false,
        allow: None,
        out: None,
    }
}

#[tokio::test]
async fn the_build_image_comes_and_goes_with_the_switch() {
    let tag = uuid::Uuid::now_v7().simple().to_string();

    // An image this host already has is ready: builds are offered, and turning them off removes
    // it, the image it was copied from untouched.
    let repo = "bragnan-test-on-demand";
    let docker = Docker::new("/var/run/docker.sock");
    copy_of_runtime(&docker, repo, &tag).await;
    let (c, _) = controller_on_demand(&format!("{repo}:{tag}")).await;
    let h = c.health().await.unwrap();
    assert!(h.builds);
    assert_eq!(h.build_image.unwrap().state, ImageState::Ready);
    let s = c.want_image(Image::Build, false, true).await.unwrap();
    assert_eq!(s.state, ImageState::Absent, "{s:?}");
    assert!(!docker.image_exists(&format!("{repo}:{tag}")).await.unwrap());
    assert!(docker.image_exists(&image()).await.unwrap());
    let h = c.health().await.unwrap();
    assert!(!h.builds);
    // Builds are refused until the image is back, with a reason a person can act on.
    let e = c.run(&build()).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    assert!(e.message.contains("apps in Rust"), "{}", e.message);
    // Turning off again changes nothing.
    assert_eq!(
        c.want_image(Image::Build, false, true).await.unwrap().state,
        ImageState::Absent
    );

    // An image no registry has: the pull runs in the background, then fails, and says why.
    let missing = format!("bragnan-test-missing-{tag}:none");
    let (c, _) = controller_on_demand(&missing).await;
    assert_eq!(
        c.health().await.unwrap().build_image.unwrap().state,
        ImageState::Absent
    );
    let s = c.want_image(Image::Build, true, true).await.unwrap();
    assert!(
        matches!(s.state, ImageState::Downloading | ImageState::Failed),
        "{s:?}"
    );
    let mut last = s;
    for _ in 0..120 {
        if last.state != ImageState::Downloading {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        last = c.health().await.unwrap().build_image.unwrap();
    }
    assert_eq!(last.state, ImageState::Failed, "{last:?}");
    assert!(last.error.is_some_and(|e| !e.is_empty()));
    assert!(!c.health().await.unwrap().builds);

    // Loaded by hand on a server the registry does not answer: it is there, and it works.
    copy_of_runtime(&docker, &format!("bragnan-test-missing-{tag}"), "none").await;
    let mut last = c.want_image(Image::Build, true, true).await.unwrap();
    for _ in 0..120 {
        if last.state != ImageState::Downloading {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        last = c.health().await.unwrap().build_image.unwrap();
    }
    assert_eq!(last.state, ImageState::Ready, "{last:?}");
    assert!(c.health().await.unwrap().builds);
    let s = c.want_image(Image::Build, false, true).await.unwrap();
    assert_eq!(s.state, ImageState::Absent, "{s:?}");
}

async fn settled(image: &Arc<OnDemandImage>) -> ImageStatus {
    for _ in 0..240 {
        if image.status().state != ImageState::Downloading {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    image.status()
}

/// An image Bragnan may not give away is made on the server (ADR-0153): from another one, which is left as it was,
/// with what was added, and as harmless to start.
#[tokio::test]
async fn an_image_is_made_here_renewed_and_removed() {
    let tag = uuid::Uuid::now_v7().simple().to_string();
    let docker = Docker::new("/var/run/docker.sock");
    copy_of_runtime(&docker, "bragnan-test-made-from", &tag).await;
    // As the browser's image: a program to start, and nothing given to it.
    let from = format!("bragnan-test-made-from:{tag}-driver");
    let spec = serde_json::json!({ "Image": format!("bragnan-test-made-from:{tag}") });
    let id = docker
        .create(&format!("bragnan-test-{tag}"), &spec)
        .await
        .unwrap();
    let starts = [
        "USER 65534:65534".to_owned(),
        "ENTRYPOINT [\"cat\"]".to_owned(),
        "CMD []".to_owned(),
    ];
    docker.commit(&id, &from, &starts).await.unwrap();
    docker.remove(&id).await.unwrap();
    let name = format!("bragnan-test-made-{tag}:1");
    let made = |script, renewed| Made {
        from: from.clone(),
        script,
        env: &[("BROWSER_ENGINE", "chrome")],
        renewed,
    };

    // A script that fails leaves no image, and says so.
    let bad = OnDemandImage::new(&docker, name.clone()).await.unwrap();
    let bad = Arc::new(bad.made(made(
        "echo 'E: no room left' >&2; echo failed; exit 3",
        Duration::MAX,
    )));
    bad.want(&docker, true).await;
    let s = settled(&bad).await;
    assert_eq!(s.state, ImageState::Failed, "{s:?}");
    assert!(s.error.unwrap().ends_with("with status 3: E: no room left"));
    assert!(!docker.image_exists(&name).await.unwrap());

    let image = OnDemandImage::new(&docker, name.clone()).await.unwrap();
    let image = Arc::new(image.made(made("echo here > /opt/made", Duration::ZERO)));
    image.want(&docker, true).await;
    assert_eq!(settled(&image).await.state, ImageState::Ready);
    let (first, base) = (
        docker.inspect_image(&name).await.unwrap(),
        docker.inspect_image(&from).await.unwrap(),
    );
    // It starts as the first one does: the same person, the same program.
    assert_eq!(first["Config"]["User"], base["Config"]["User"]);
    assert_eq!(
        first["Config"]["Entrypoint"],
        serde_json::json!(["cat"]),
        "{first}"
    );
    // Nothing of how it was made is left in it.
    assert!(
        first["Config"]["Cmd"].as_array().is_none_or(Vec::is_empty),
        "{first}"
    );
    assert_eq!(first["Config"]["Labels"]["bragnan.sandbox"], "", "{first}");
    assert!(
        first["Config"]["Env"]
            .to_string()
            .contains("BROWSER_ENGINE=chrome")
    );

    // Old, it is made again behind the one that serves, which then goes.
    assert_eq!(image.want(&docker, true).await.state, ImageState::Ready);
    let mut now = first.clone();
    for _ in 0..240 {
        now = docker.inspect_image(&name).await.unwrap();
        if now["Id"] != first["Id"] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_ne!(now["Id"], first["Id"], "it was not made again");

    // Whatever is still being removed is gone the second time at the latest.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(image.want(&docker, false).await.state, ImageState::Absent);
    assert!(!docker.image_exists(&name).await.unwrap());
    assert!(!docker.image_exists(first["Id"].as_str().unwrap()).await.unwrap());
    assert!(docker.image_exists(&from).await.unwrap());
    for name in [from, format!("bragnan-test-made-from:{tag}")] {
        docker.remove_image(&name).await.unwrap();
    }
}
