//! What Meta's webhooks share (WhatsApp and Messenger): the subscription check, answered with its
//! challenge, and the signature of every call.

use aws_lc_rs::hmac;
use bragnan_core::error::{Error, ErrorKind};

use crate::channel::{Hook, HookReply};
use crate::hex;

/// The challenge to echo when Meta's subscription check carries the verify token.
pub(crate) fn verify<'a>(
    verify_token: &str,
    mode: Option<&str>,
    token: Option<&str>,
    challenge: Option<&'a str>,
) -> Option<&'a str> {
    let ok = mode == Some("subscribe")
        && token.is_some_and(|t| {
            aws_lc_rs::constant_time::verify_slices_are_equal(t.as_bytes(), verify_token.as_bytes()).is_ok()
        });
    if ok { challenge } else { None }
}

/// Checks `X-Hub-Signature-256` (`sha256=<hex HMAC-SHA256 of the raw body>`).
pub(crate) fn signed(app_secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("sha256=")) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, app_secret.as_bytes());
    let expected = hex(hmac::sign(&key, body).as_ref());
    aws_lc_rs::constant_time::verify_slices_are_equal(
        expected.as_bytes(),
        given.to_ascii_lowercase().as_bytes(),
    )
    .is_ok()
}

/// A `GET` is the subscription check; a `POST` must be signed with the app secret. Returns the
/// reply to a check, or `None` when the call is a signed `POST` to read.
pub(crate) fn check(
    hook: &Hook<'_>,
    verify_token: &str,
    app_secret: &str,
) -> Result<Option<HookReply>, Error> {
    if hook.get {
        return verify(
            verify_token,
            hook.param("hub.mode"),
            hook.param("hub.verify_token"),
            hook.param("hub.challenge"),
        )
        .filter(|c| c.len() <= 200)
        .map(|c| Some(HookReply::Echo(c.to_owned())))
        .ok_or_else(|| Error::new(ErrorKind::Forbidden, "Verification failed."));
    }
    if !signed(app_secret, hook.body, hook.header("x-hub-signature-256")) {
        return Err(Error::new(
            ErrorKind::Unauthenticated,
            "Invalid or missing signature.",
        ));
    }
    Ok(None)
}
