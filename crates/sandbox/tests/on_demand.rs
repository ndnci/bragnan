//! The app build image on demand (ADR-0045), against the real container engine: the controller
//! pulls it when app builds are turned on, removes it when they are turned off, and refuses
//! builds until it is there. Needs Docker; uses copies of the runtime image under unique names,
//! and a name no registry has, so nothing is downloaded.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::Image;
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::images::ImageState;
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
