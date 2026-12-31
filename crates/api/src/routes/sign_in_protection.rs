//! What protects the sign-in (ADR-0278): how many wrong passwords are accepted, who waits because of them, and the
//! check against robots.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use bragnan_core::{
    Error,
    access::Capability,
    config::{RobotCheck, RobotService},
};
use bragnan_db::{AuditEntry, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::{
    auth::{Authed, ClientMeta},
    error::{ApiResult, Problem},
    robot_check::{Trouble, Verdict},
    routes::instance_settings::{InstanceSettingInput, stored},
    sign_in_guard::{Kind, Rules, Who},
    state::AppState,
};

const KNOWN: &str = "sign-in.known-device";
/// How long a device stays known to an account without signing in to it again.
const KNOWN_DAYS: i64 = 365;

pub(super) fn rules(state: &AppState) -> Rules {
    Rules {
        tries: state.cfg.sign_in_tries,
        wait: state.cfg.sign_in_wait,
    }
}

/// The cookie of an account: its name says nothing of whose it is.
fn known_cookie(email: &str) -> (String, String) {
    let email = email.trim().to_lowercase();
    let hash = Sha256::digest(email.as_bytes());
    let short: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
    (format!("bragnan_known_{short}"), email)
}

/// Whether somebody signed in to this account from this browser before: nobody else can write that cookie.
pub(super) async fn is_known(state: &AppState, jar: &CookieJar, email: &str) -> Result<bool, Error> {
    let (name, email) = known_cookie(email);
    let Some(cookie) = jar.get(&name) else {
        return Ok(false);
    };
    let signer = super::files::signer(state).await?;
    Ok(signer.signed_words(KNOWN, &email, cookie.value()))
}

pub(super) async fn remember(state: &AppState, jar: CookieJar, email: &str) -> Result<CookieJar, Error> {
    let (name, email) = known_cookie(email);
    let signed = super::files::signer(state).await?.sign_words(KNOWN, &email);
    Ok(jar.add(
        Cookie::build((name, signed))
            .http_only(true)
            .secure(state.cfg.secure_cookies())
            .same_site(SameSite::Strict)
            .path("/api/v1/auth")
            .max_age(time::Duration::days(KNOWN_DAYS))
            .build(),
    ))
}

fn asked_of(state: &AppState, check: &RobotCheck, who: &[Who], known: bool) -> bool {
    if check.only_after_failures {
        !known && state.guard.doubts(who, rules(state))
    } else {
        true
    }
}

/// Before a password is looked at: nobody of these waits, and the check against robots is passed when it is asked for.
/// Its absence is said without counting a try: the page did not know that it was needed.
pub(super) async fn begin(
    state: &AppState,
    who: &[Who],
    known: bool,
    answer: Option<&str>,
) -> Result<(), Error> {
    let check = state.cfg.robot_check.as_ref();
    let check = check.filter(|c| asked_of(state, c, who, known));
    let answer = answer.map(str::trim).filter(|a| !a.is_empty());
    if check.is_some() && answer.is_none() {
        // Somebody who waits hears that first.
        return Err(state
            .guard
            .waits(who)
            .map_or_else(|| Error::field("check", "required"), Error::wait));
    }
    state.guard.begin(who, rules(state)).map_err(Error::wait)?;
    if let (Some(check), Some(answer)) = (check, answer) {
        match state.robot_checks.passes(check, answer).await {
            Verdict::Passed => {}
            Verdict::Refused => return Err(Error::field("check", "refused")),
            // Its service is away: the page asks again, and gets the calculation that replaces it.
            Verdict::Trouble(_) => {
                state.guard.not_made(who);
                return Err(Error::field("check", "required"));
            }
        }
    }
    Ok(())
}

/// What the sign-in page shows before somebody signs in.
#[derive(Serialize, ToSchema)]
pub struct SignInRobotCheck {
    /// `own`, `turnstile`, `hcaptcha`, `recaptcha` or `friendly_captcha`; absent when nothing is asked. `own` also
    /// replaces a service that does not answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<&'static str>,
    /// The public key of the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_key: Option<String>,
    /// Whether this address has to pass it now. An account may need it although the address does not: signing in
    /// answers `check: required` then.
    pub needed: bool,
    /// With `own`: what to work on. Send it back followed by `.` and a number such that the SHA-256 of the whole
    /// begins with as many zero bits as its second part says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puzzle: Option<String>,
}

#[utoipa::path(get, operation_id = "signInRobotCheck", path = "/api/v1/auth/robot-check", tag = "auth",
    responses((status = 200, body = SignInRobotCheck)))]
pub async fn robot_check(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
) -> Json<SignInRobotCheck> {
    let Some(check) = state.cfg.robot_check.as_ref() else {
        return Json(SignInRobotCheck {
            service: None,
            site_key: None,
            needed: false,
            puzzle: None,
        });
    };
    let service = state.robot_checks.in_use(check);
    let own = service == RobotService::Own;
    Json(SignInRobotCheck {
        service: Some(service.as_str()),
        site_key: (!own).then(|| check.site_key.clone()),
        needed: asked_of(&state, check, &Who::address(meta.ip.as_deref()), false),
        puzzle: own.then(|| state.robot_checks.puzzle()),
    })
}

/// Somebody who waits before the next try.
#[derive(Serialize, ToSchema)]
pub struct HeldBack {
    pub id: String,
    pub kind: Kind,
    /// The address, or the email.
    pub name: String,
    pub seconds: u64,
    /// An address of a private network: that of a proxy which does not say who is behind it, most of the time. Then
    /// everybody shares it.
    pub private: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SignInProtection {
    pub tries: u32,
    pub minutes: u64,
    pub held: Vec<HeldBack>,
    /// Sign-ins refused because of a wrong password during the last 24 hours, and from how many addresses.
    pub refused: i64,
    pub refused_from: i64,
    /// The check that is set, and what is wrong with its service now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<Trouble>,
    /// Accounts in use, and those with a second step: an authenticator or a passkey.
    pub people: i64,
    pub with_second_step: i64,
}

#[utoipa::path(get, operation_id = "getSignInProtection", path = "/api/v1/admin/sign-in-protection", tag = "settings",
    responses((status = 200, body = SignInProtection), (status = 403, body = Problem)))]
pub async fn get_protection(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<SignInProtection>> {
    ctx.require(Capability::Server)?;
    let (refused, refused_from): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(DISTINCT ip) FROM audit_log
          WHERE action = 'auth.login' AND outcome = 'failure' AND created_at > now() - interval '24 hours'",
    )
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)?;
    let (people, with_second_step): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = u.id AND t.confirmed_at IS NOT NULL)
             OR EXISTS (SELECT 1 FROM user_passkeys p WHERE p.user_id = u.id))
           FROM users u WHERE u.disabled_at IS NULL",
    )
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)?;
    let r = rules(&state);
    let held = state.guard.held().into_iter().take(200).map(|h| HeldBack {
        private: h.kind == Kind::Address && h.name.parse().map_or(true, bragnan_net::is_non_public),
        id: h.id,
        kind: h.kind,
        name: h.name,
        seconds: h.left.as_secs() + 1,
    });
    Ok(Json(SignInProtection {
        tries: r.tries,
        minutes: r.wait.as_secs() / 60,
        held: held.collect(),
        refused,
        refused_from,
        check: state.cfg.robot_check.as_ref().map(|c| c.service.as_str()),
        trouble: state
            .cfg
            .robot_check
            .as_ref()
            .and_then(|_| state.robot_checks.trouble()),
        people,
        with_second_step,
    }))
}

/// Lets somebody who waits try again at once.
#[utoipa::path(delete, operation_id = "letSignIn", path = "/api/v1/admin/sign-in-protection/held/{id}", tag = "settings",
    params(("id" = String, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn let_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    ctx.require(Capability::Server)?;
    if !state.guard.let_in(&id) {
        return Err(Error::not_found().into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            ..AuditEntry::new("auth.let_in", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct RobotCheckTry {
    #[serde(flatten)]
    pub setting: InstanceSettingInput,
    /// What the check gave the page.
    pub answer: String,
}

/// Tries a check before it is on, with what is typed in its form and an answer it gave in this browser. Nothing is saved.
/// `check: refused` when the service refuses the answer, `secret: refused` when it does not know the secret key,
/// `setting: unreachable` when it does not answer.
#[utoipa::path(post, operation_id = "tryRobotCheck", path = "/api/v1/admin/sign-in-protection/try", tag = "settings",
    request_body = RobotCheckTry,
    responses((status = 204), (status = 403, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn try_check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<RobotCheckTry>,
) -> ApiResult<StatusCode> {
    let unit = super::instance_settings::editable(&state, &ctx, "robot_check")?;
    super::instance_settings::limit(&state, &ctx)?;
    let stored = stored(&state).await?;
    let values = bragnan_settings::read(&state.environment, unit, &body.setting.values, &stored)?;
    let cfg = state
        .environment
        .checked(&stored.with(unit, Some(values)), unit)?;
    let check = cfg
        .robot_check
        .ok_or_else(|| Error::field("service", "required"))?;
    match state.robot_checks.tried(&check, &body.answer).await {
        Verdict::Passed => Ok(StatusCode::NO_CONTENT),
        Verdict::Refused => Err(Error::field("check", "refused").into()),
        Verdict::Trouble(Trouble::Key) => Err(Error::field("secret", "refused").into()),
        Verdict::Trouble(Trouble::Silent) => Err(Error::field("setting", "unreachable").into()),
    }
}
