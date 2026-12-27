//! Bank accounts (ADR-0216): what people's banks say of their accounts, read only, by SimpleFIN, Enable Banking or a statement
//! file. Keys and addresses are sealed and never returned.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use bragnan_bank::files::table::{self, Columns};
use bragnan_bank::files::{self, Format};
use bragnan_bank::store::{self, Account, KeyShown, Source, Told, Way, Which};
use bragnan_bank::{FEATURE, Failure, Kind, Line, SeenAccount, enable, simplefin, sync};
use bragnan_core::{Error, ErrorKind, app_links, reference};
use bragnan_db::{Scope, db_err};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    auth::Authed,
    error::{ApiError, ApiResult, Problem},
    state::AppState,
};

/// Lines given in one answer.
const PAGE: i64 = 100;
/// Lines of a file shown before it is read.
const SAMPLE: usize = 6;

/// Each call reaches another service: limited like sign-in attempts.
fn limit(state: &AppState, user: Uuid) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("bank|{user}")) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

fn offered(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "bank accounts are turned off on this instance",
    ))
}

/// Where banks send the person back: the application at Enable Banking must know this address.
fn redirect(state: &AppState) -> String {
    format!("{}/api/v1/bank/back", state.cfg.public_url.trim_end_matches('/'))
}

async fn read_source(state: &AppState, scope: Scope, id: Uuid) -> Result<Source, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let s = store::source(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(s)
}

/// Reads a source just made or signed in to again; what went wrong is written on it. A bank may take minutes to give a year of
/// lines: nobody waits for it.
fn first_sync(state: &AppState, scope: Scope, id: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = sync::source(&state.db, &state.envelope, &state.bank, scope, id).await {
            tracing::warn!(error = %e.message, "the first look at a bank failed");
        }
    });
}

#[derive(Serialize, ToSchema)]
#[schema(as = BankOverview)]
pub struct OverviewDto {
    pub sources: Vec<Source>,
    pub accounts: Vec<Account>,
    /// The person's key of Enable Banking, without its secret.
    pub key: Option<KeyShown>,
    /// The address to give to their application there.
    pub redirect_url: String,
    /// Where they make that key, and where they make a token of SimpleFIN.
    pub enable_site: &'static str,
    pub simplefin_site: &'static str,
    /// Off: what is there stays, and is neither read again nor given to the assistant.
    pub on: bool,
}

/// The banks the person connected and their accounts.
#[utoipa::path(get, operation_id = "getBank", path = "/api/v1/bank", tag = "bank",
    responses((status = 200, body = OverviewDto), (status = 401, body = Problem)))]
pub async fn overview(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<OverviewDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let sources = store::sources(&mut tx).await?;
    let accounts = store::accounts(&mut tx).await?;
    let key = store::key_shown(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(OverviewDto {
        sources,
        accounts,
        key,
        redirect_url: redirect(&state),
        enable_site: enable::SITE,
        simplefin_site: simplefin::SITE,
        on: state.cfg.features.has(FEATURE),
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct LinesQuery {
    /// Words of the other side or of the text of a line.
    #[serde(default)]
    pub q: String,
    pub account: Option<Uuid>,
    /// `out` or `in`; both when absent.
    pub way: Option<Way>,
    /// The first and the last day (`2026-05-04`).
    pub from: Option<String>,
    pub to: Option<String>,
    /// Lines already read.
    #[serde(default)]
    pub skip: i64,
}

#[derive(Serialize, ToSchema)]
#[schema(as = BankLines)]
pub struct LinesDto {
    pub lines: Vec<Told>,
    /// There are more than those given.
    pub more: bool,
}

fn day(field: &str, said: Option<String>) -> Result<Option<time::Date>, Error> {
    said.filter(|s| !s.is_empty())
        .map(|s| bragnan_bank::day(&s).ok_or_else(|| Error::field(field, "invalid")))
        .transpose()
}

/// The lines of the accounts, the latest first.
#[utoipa::path(get, operation_id = "listBankLines", path = "/api/v1/bank/lines", tag = "bank", params(LinesQuery),
    responses((status = 200, body = LinesDto), (status = 401, body = Problem)))]
pub async fn lines(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<LinesQuery>,
) -> ApiResult<Json<LinesDto>> {
    let which = Which {
        words: q.q,
        from: day("from", q.from)?,
        to: day("to", q.to)?,
        account: q.account,
        way: q.way,
        ..Which::default()
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut lines = store::lines(&mut tx, &which, PAGE + 1, q.skip).await?;
    tx.commit().await.map_err(db_err)?;
    let more = lines.len() as i64 > PAGE;
    lines.truncate(PAGE as usize);
    Ok(Json(LinesDto { lines, more }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewSimplefinSource)]
pub struct SimplefinBody {
    /// The setup token made at SimpleFIN. It works once, and is never returned.
    pub token: String,
    #[serde(default)]
    pub label: String,
    /// A source whose access was taken back: this one takes its place.
    pub source_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "connectSimplefin", path = "/api/v1/bank/simplefin", tag = "bank",
    request_body = SimplefinBody,
    responses((status = 201, body = Source), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn connect_simplefin(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<SimplefinBody>,
) -> ApiResult<(StatusCode, Json<Source>)> {
    offered(&state)?;
    let token = Zeroizing::new(body.token);
    if token.trim().is_empty() {
        return Err(Error::field("token", "required").into());
    }
    if token.len() > 4000 {
        return Err(Error::field("token", "too_long").into());
    }
    let label = store::label(&body.label, "SimpleFIN")?;
    let scope = ctx.scope();
    // Before the token is used: it works once.
    let mut tx = state.db.scoped(scope).await?;
    match body.source_id {
        Some(id) if store::source(&mut tx, id).await?.kind() != Kind::Simplefin => {
            return Err(Error::field("source_id", "invalid").into());
        }
        Some(_) => {}
        None => store::room(&mut tx).await?,
    }
    tx.commit().await.map_err(db_err)?;
    limit(&state, ctx.user_id)?;
    let access = simplefin::claim(&state.bank, &token)
        .await
        .map_err(|f| f.into_field("token"))?;
    let mut tx = state.db.scoped(scope).await?;
    let id = store::keep_access(&mut tx, &state.envelope, scope, body.source_id, &label, &access).await?;
    tx.commit().await.map_err(db_err)?;
    first_sync(&state, scope, id);
    Ok((StatusCode::CREATED, Json(read_source(&state, scope, id).await?)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewBankKey)]
pub struct KeyBody {
    pub application_id: String,
    /// The private key of the application (`.pem`). Never returned.
    pub key: String,
}

/// Keeps the person's own key of Enable Banking, once it works.
#[utoipa::path(put, operation_id = "saveBankKey", path = "/api/v1/bank/key", tag = "bank", request_body = KeyBody,
    responses((status = 200, body = KeyShown), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn save_key(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<KeyBody>,
) -> ApiResult<Json<KeyShown>> {
    offered(&state)?;
    let application_id = body.application_id.trim().to_owned();
    let pem = Zeroizing::new(body.key);
    if application_id.is_empty() {
        return Err(Error::field("application_id", "required").into());
    }
    if application_id.len() > 100
        || !application_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Error::field("application_id", "invalid").into());
    }
    if pem.len() > 20_000 || bragnan_vault::rs256::key(&pem).is_none() {
        return Err(Error::field("key", "invalid").into());
    }
    limit(&state, ctx.user_id)?;
    let key = enable::Key { application_id, pem };
    let application = enable::application(&state.bank, &key, &redirect(&state))
        .await
        .map_err(|f| {
            let refused = matches!(f, Failure::AuthFailed);
            f.into_field(if refused { "key" } else { "application_id" })
        })?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    store::keep_key(&mut tx, &state.envelope, scope, &key, &application.countries).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(KeyShown {
        application_id: key.application_id,
        countries: application.countries,
    }))
}

/// Forgets the key. What was read stays; the banks it opened are not read any more.
#[utoipa::path(delete, operation_id = "forgetBankKey", path = "/api/v1/bank/key", tag = "bank",
    responses((status = 204), (status = 401, body = Problem)))]
pub async fn forget_key(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    store::forget_key(&mut tx, scope).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn key(state: &AppState, scope: Scope) -> Result<enable::Key, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let key = store::key(&mut tx, &state.envelope, scope).await?;
    tx.commit().await.map_err(db_err)?;
    key.ok_or_else(|| Error::field("key", "required"))
}

#[derive(Deserialize, IntoParams)]
pub struct BanksQuery {
    /// Two letters (ISO 3166).
    pub country: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = BankChoice)]
pub struct BankDto {
    pub name: String,
    /// Days the permission lasts there.
    pub days: i64,
}

/// The banks of a country that Enable Banking reads.
#[utoipa::path(get, operation_id = "listBanks", path = "/api/v1/bank/banks", tag = "bank", params(BanksQuery),
    responses((status = 200, body = Vec<BankDto>), (status = 403, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn banks(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<BanksQuery>,
) -> ApiResult<Json<Vec<BankDto>>> {
    offered(&state)?;
    let country = reference::country(&q.country).ok_or_else(|| Error::field("country", "invalid"))?;
    let key = key(&state, ctx.scope()).await?;
    limit(&state, ctx.user_id)?;
    let banks = enable::banks(&state.bank, &key, &country)
        .await
        .map_err(|f| f.into_field("country"))?;
    Ok(Json(
        banks
            .into_iter()
            .map(|b| BankDto {
                name: b.name,
                days: b.longest.whole_days(),
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewBankConnection)]
pub struct ConnectBody {
    /// The bank and its country, as `listBanks` gives them; not needed with `source_id`.
    #[serde(default)]
    pub bank: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub label: String,
    /// A bank whose permission is over: the person gives it again.
    pub source_id: Option<Uuid>,
    /// The language of the pages of the bank (`fr`).
    #[serde(default)]
    pub language: String,
}

/// Asks a bank for the permission to read: gives the address where the person says yes.
#[utoipa::path(post, operation_id = "connectBank", path = "/api/v1/bank/connect", tag = "bank", request_body = ConnectBody,
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<ConnectBody>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    offered(&state)?;
    let scope = ctx.scope();
    let (name, country) = match body.source_id {
        Some(id) => {
            let s = read_source(&state, scope, id).await?;
            match (s.bank, s.country) {
                (Some(b), Some(c)) => (b, c),
                _ => return Err(Error::field("source_id", "invalid").into()),
            }
        }
        None => (body.bank, body.country),
    };
    let country = reference::country(&country).ok_or_else(|| Error::field("country", "invalid"))?;
    let key = key(&state, scope).await?;
    limit(&state, ctx.user_id)?;
    let bank = enable::banks(&state.bank, &key, &country)
        .await
        .map_err(|f| f.into_field("bank"))?
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| Error::field("bank", "invalid"))?;
    let label = store::label(&body.label, &bank.name)?;
    let mut tx = state.db.scoped(scope).await?;
    let (_, said) = store::leave(&mut tx, scope, body.source_id, &label, &bank.name, &country).await?;
    let language = Some(body.language.as_str())
        .filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()))
        .unwrap_or("en");
    // Nothing is kept of a bank that does not answer.
    let url = enable::begin(&state.bank, &key, &bank, &redirect(&state), &said, language)
        .await
        .map_err(|f| f.into_field("bank"))?;
    tx.commit().await.map_err(db_err)?;
    Ok(crate::routes::oauth::started(url))
}

#[derive(Deserialize, IntoParams)]
pub struct BackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// The person comes back from their bank. Only the one who left can finish: their session finds the source.
#[utoipa::path(get, operation_id = "bankBack", path = "/api/v1/bank/back", tag = "bank", params(BackQuery),
    responses((status = 303, description = "To the section of the banks, with the outcome in the fragment")))]
pub async fn back(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<BackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/').to_owned();
    let Ok(Authed(ctx)) = auth else {
        return Redirect::to(&format!("{base}/login")).into_response();
    };
    let outcome = match arrive(&state, ctx.scope(), &q).await {
        Ok(()) => "connected".to_owned(),
        Err(e) => {
            tracing::info!(error = %e.message, "a bank was not connected");
            e.fields
                .first()
                .map_or_else(|| "protocol".into(), |f| f.code.clone())
        }
    };
    let path = app_links::section("bank").unwrap_or("/account/bank");
    Redirect::to(&format!("{base}{path}#oauth={outcome}")).into_response()
}

async fn arrive(state: &AppState, scope: Scope, q: &BackQuery) -> Result<(), Error> {
    offered(state)?;
    let said = q
        .state
        .as_deref()
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or_else(|| Error::field("state", "expired"))?;
    let mut tx = state.db.scoped(scope).await?;
    let source = store::back(&mut tx, said).await?;
    tx.commit().await.map_err(db_err)?;
    let source = source.ok_or_else(|| Error::field("state", "expired"))?;
    let session = match (&q.error, &q.code) {
        (None, Some(code)) if !code.is_empty() && code.len() <= 2000 => {
            let key = key(state, scope).await?;
            enable::session(&state.bank, &key, code).await
        }
        _ => Err(Failure::Refused),
    };
    let mut tx = state.db.scoped(scope).await?;
    let session = match session {
        Ok(s) => s,
        Err(f) => {
            store::gave_up(&mut tx, source.id).await?;
            tx.commit().await.map_err(db_err)?;
            return Err(f.into_field("bank"));
        }
    };
    store::arrived(&mut tx, scope, &source, &session).await?;
    tx.commit().await.map_err(db_err)?;
    first_sync(state, scope, source.id);
    Ok(())
}

#[derive(Deserialize, IntoParams)]
pub struct FileQuery {
    /// What the person calls this account: the name of the file by default.
    #[serde(default)]
    pub label: String,
    /// The source of an earlier file: the lines of this one are added to it.
    pub source_id: Option<Uuid>,
    /// For a table: what each column is, as JSON (`StatementColumns`). Guessed when absent.
    pub columns: Option<String>,
    /// For a table, which does not say it: the currency (`EUR`).
    #[serde(default)]
    pub currency: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = StatementLine)]
pub struct SampleDto {
    pub day: String,
    pub amount: String,
    pub who: Option<String>,
    pub what: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Statement)]
pub struct StatementDto {
    pub format: Format,
    /// The titles of the columns of a table; empty ones have none.
    pub titles: Vec<String>,
    /// Its first rows, as they are written.
    pub rows: Vec<Vec<String>>,
    /// What each column is, as guessed or as asked for.
    pub columns: Option<Columns>,
    /// The first lines as they are understood, and how many there are.
    pub lines: Vec<SampleDto>,
    pub count: usize,
    pub accounts: usize,
}

/// A file as it is understood.
struct Understood {
    said: StatementDto,
    accounts: Vec<SeenAccount>,
    /// The lines of a table: the person says which account they are of.
    table: Vec<Line>,
}

async fn understand(body: Bytes, columns: Option<String>) -> Result<Understood, Error> {
    if body.len() > files::MAX_BYTES {
        return Err(Error::field("file", "too_large"));
    }
    let asked: Option<Columns> = columns
        .filter(|c| !c.is_empty())
        .map(|c| serde_json::from_str(&c).map_err(|_| Error::field("columns", "invalid")))
        .transpose()?;
    let not_statement = || Error::field("file", "not_statement");
    tokio::task::spawn_blocking(move || {
        let text = files::decode(&body);
        let format = files::format(&text);
        let sample = |lines: &[&Line]| -> Vec<SampleDto> {
            lines
                .iter()
                .take(SAMPLE)
                .map(|l| SampleDto {
                    day: l.day.to_string(),
                    amount: l.amount.to_string(),
                    who: l.who.clone(),
                    what: l.what.clone(),
                })
                .collect()
        };
        if format != Format::Table {
            let accounts = files::read(format, &text).map_err(|_| not_statement())?;
            let all: Vec<&Line> = accounts.iter().flat_map(|a| &a.lines).collect();
            return Ok(Understood {
                said: StatementDto {
                    format,
                    titles: Vec::new(),
                    rows: Vec::new(),
                    columns: None,
                    lines: sample(&all),
                    count: all.len(),
                    accounts: accounts.len(),
                },
                accounts,
                table: Vec::new(),
            });
        }
        let t = table::table(&text).ok_or_else(not_statement)?;
        let columns = asked.or_else(|| table::guess(&t));
        let lines = columns.map(|c| table::lines(&t, &c)).unwrap_or_default();
        Ok(Understood {
            said: StatementDto {
                format,
                rows: t.rows.iter().take(SAMPLE).cloned().collect(),
                titles: t.titles,
                columns,
                lines: sample(&lines.iter().collect::<Vec<_>>()),
                count: lines.len(),
                accounts: 1,
            },
            accounts: Vec::new(),
            table: lines,
        })
    })
    .await
    .map_err(|_| not_statement())?
}

/// Looks at a statement without keeping anything: what it is, and how its lines are understood.
#[utoipa::path(post, operation_id = "lookAtStatement", path = "/api/v1/bank/file/look", tag = "bank", params(FileQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 200, body = StatementDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn look(
    State(state): State<AppState>,
    Authed(_ctx): Authed,
    Query(q): Query<FileQuery>,
    body: Bytes,
) -> ApiResult<Json<StatementDto>> {
    offered(&state)?;
    Ok(Json(understand(body, q.columns).await?.said))
}

/// Keeps the lines of a statement (CSV, OFX, CAMT.053). Those that are already there are not added again.
#[utoipa::path(post, operation_id = "importStatement", path = "/api/v1/bank/file", tag = "bank", params(FileQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = Source), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<FileQuery>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Source>)> {
    offered(&state)?;
    let label = store::label(&q.label, "Statement")?;
    let read = understand(body, q.columns).await?;
    if read.said.count == 0 {
        return Err(Error::field("file", "no_lines").into());
    }
    let mut accounts = read.accounts;
    if read.said.format == Format::Table {
        let currency =
            reference::currency(&q.currency).ok_or_else(|| Error::field("currency", "required"))?;
        accounts.push(SeenAccount {
            // One account for each currency of a source: a file says nothing of the account it is of.
            remote_id: currency.clone(),
            handle: None,
            bank: None,
            name: label.clone(),
            ending: None,
            currency,
            balance: None,
            balance_on: None,
            lines: read.table,
        });
    }
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let id = match q.source_id {
        Some(id) => {
            if store::source(&mut tx, id).await?.kind() != Kind::File {
                return Err(Error::field("source_id", "invalid").into());
            }
            id
        }
        None => store::create_file(&mut tx, scope, &label).await?,
    };
    for a in &accounts {
        store::keep_account(&mut tx, scope, id, a).await?;
    }
    store::read_from_file(&mut tx, id).await?;
    let source = store::source(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(source)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = BankSourceUpdate)]
pub struct UpdateBody {
    pub label: String,
}

#[utoipa::path(patch, operation_id = "renameBankSource", path = "/api/v1/bank/sources/{id}", tag = "bank",
    params(("id" = Uuid, Path)), request_body = UpdateBody,
    responses((status = 200, body = Source), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> ApiResult<Json<Source>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    store::rename(&mut tx, id, &body.label).await?;
    let source = store::source(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(source))
}

/// Takes a bank out of Bragnan with its accounts and their lines, and ends the permission given there.
#[utoipa::path(delete, operation_id = "removeBankSource", path = "/api/v1/bank/sources/{id}", tag = "bank",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let removed = store::delete(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    sync::close(&state.db, &state.envelope, &state.bank, scope, &removed).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Reads a bank now, also one that failed too many times.
#[utoipa::path(post, operation_id = "syncBankSource", path = "/api/v1/bank/sources/{id}/sync", tag = "bank",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Source, description = "The source, with the outcome in `status`"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn sync_now(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Source>> {
    offered(&state)?;
    let scope = ctx.scope();
    // Unknown sources are refused before anything is counted.
    read_source(&state, scope, id).await?;
    limit(&state, ctx.user_id)?;
    let _ = sync::source(&state.db, &state.envelope, &state.bank, scope, id).await?;
    Ok(Json(read_source(&state, scope, id).await?))
}
