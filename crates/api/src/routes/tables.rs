//! Tables people make, their columns, rows and views (ADR-0182).
//!
//! Everything runs in the caller's scope: row-level security shows the tables of the caller's workspaces and lets only
//! owners, admins and members change them. The agent uses the same functions through its tools.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query as UrlQuery, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err};
use bragnan_tables::{
    self as tables, Actor, Changed, Detail, FEATURE, Field, FieldRequest, Table, TableRequest,
    import::{self, Import, Plan, Received},
    pins::{self, Pin, PinRequest},
    query::{self, Filter, Found, Page, Query, Sort, Summary, SummaryRequest},
    rows::{self, Saved, Saving},
    views::{self, View, ViewRequest},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "Tables are turned off on this instance.",
        ))
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TablesQuery {
    /// Also those put away.
    #[serde(default)]
    pub archived: bool,
}

#[utoipa::path(get, operation_id = "listTables", path = "/api/v1/tables", tag = "tables", params(TablesQuery),
    responses((status = 200, body = Vec<Table>), (status = 403, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    UrlQuery(q): UrlQuery<TablesQuery>,
) -> ApiResult<Json<Vec<Table>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = tables::list(&mut tx, q.archived).await?;
    commit(tx).await?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createTable", path = "/api/v1/tables", tag = "tables", request_body = TableRequest,
    responses((status = 201, body = Detail), (status = 403, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<TableRequest>,
) -> ApiResult<(StatusCode, Json<Detail>)> {
    on(&state)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let made = tables::create(&mut tx, Actor::user(scope.user_id), req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

#[utoipa::path(get, operation_id = "getTable", path = "/api/v1/tables/{id}", tag = "tables", params(("id" = Uuid, Path)),
    responses((status = 200, body = Detail), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Detail>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let table = tables::detail(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(table))
}

#[utoipa::path(patch, operation_id = "updateTable", path = "/api/v1/tables/{id}", tag = "tables",
    params(("id" = Uuid, Path)), request_body = TableRequest,
    responses((status = 200, body = Detail), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<TableRequest>,
) -> ApiResult<Json<Detail>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let table = tables::update(&mut tx, id, req).await?;
    commit(tx).await?;
    Ok(Json(table))
}

/// Deletes a table with its columns, its rows and their history, for good.
#[utoipa::path(delete, operation_id = "deleteTable", path = "/api/v1/tables/{id}", tag = "tables",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    tables::delete(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Columns ────────────────────────────────────────────────────────────────

#[utoipa::path(post, operation_id = "addTableField", path = "/api/v1/tables/{id}/fields", tag = "tables",
    params(("id" = Uuid, Path)), request_body = FieldRequest,
    responses((status = 201, body = Field), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn add_field(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<FieldRequest>,
) -> ApiResult<(StatusCode, Json<Field>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let field = tables::add_field(&mut tx, id, req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(field)))
}

/// Changes a column. A new kind keeps the values that can follow it; the others are only emptied with `accept_loss`.
#[utoipa::path(patch, operation_id = "updateTableField", path = "/api/v1/tables/{id}/fields/{field_id}", tag = "tables",
    params(("id" = Uuid, Path), ("field_id" = Uuid, Path)), request_body = FieldRequest,
    responses((status = 200, body = Changed), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn update_field(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, field_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<FieldRequest>,
) -> ApiResult<Json<Changed>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let changed = tables::update_field(&mut tx, id, field_id, req).await?;
    commit(tx).await?;
    Ok(Json(changed))
}

/// Deletes a column and what it held in every row.
#[utoipa::path(delete, operation_id = "deleteTableField", path = "/api/v1/tables/{id}/fields/{field_id}", tag = "tables",
    params(("id" = Uuid, Path), ("field_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete_field(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, field_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    tables::delete_field(&mut tx, id, field_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Rows ───────────────────────────────────────────────────────────────────

/// The rows that match conditions and words, in an order.
#[utoipa::path(post, operation_id = "findTableRows", path = "/api/v1/tables/{id}/rows/find", tag = "tables",
    params(("id" = Uuid, Path)), request_body = Query,
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn find_rows(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Query>,
) -> ApiResult<Json<Page>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let page = query::find_rows(&mut tx, id, &req).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// How many rows match, in all and for each value of a column, with sums, averages and extremes.
#[utoipa::path(post, operation_id = "summarizeTable", path = "/api/v1/tables/{id}/summary", tag = "tables",
    params(("id" = Uuid, Path)), request_body = SummaryRequest,
    responses((status = 200, body = Summary), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn summary(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SummaryRequest>,
) -> ApiResult<Json<Summary>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let summary = query::summary(&mut tx, id, &req).await?;
    commit(tx).await?;
    Ok(Json(summary))
}

/// Adds and changes rows, all of them or none.
#[utoipa::path(post, operation_id = "saveTableRows", path = "/api/v1/tables/{id}/rows", tag = "tables",
    params(("id" = Uuid, Path)), request_body = Saving,
    responses((status = 200, body = Saved), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn save_rows(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Saving>,
) -> ApiResult<Json<Saved>> {
    on(&state)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let saved = rows::save(&mut tx, Actor::user(scope.user_id), id, req).await?;
    commit(tx).await?;
    Ok(Json(saved))
}

#[derive(Deserialize, ToSchema)]
pub struct DeleteRowsRequest {
    pub rows: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct DeletedRows {
    pub deleted: u64,
}

/// Deletes rows with their history, for good.
#[utoipa::path(post, operation_id = "deleteTableRows", path = "/api/v1/tables/{id}/rows/delete", tag = "tables",
    params(("id" = Uuid, Path)), request_body = DeleteRowsRequest,
    responses((status = 200, body = DeletedRows), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn delete_rows(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<DeleteRowsRequest>,
) -> ApiResult<Json<DeletedRows>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let deleted = rows::delete(&mut tx, id, &req.rows).await?;
    commit(tx).await?;
    Ok(Json(DeletedRows { deleted }))
}

/// A row with what it names, the rows that name it and what happened to it.
#[utoipa::path(get, operation_id = "getTableRow", path = "/api/v1/tables/{id}/rows/{row_id}", tag = "tables",
    params(("id" = Uuid, Path), ("row_id" = Uuid, Path)),
    responses((status = 200, body = rows::Detail), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get_row(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, row_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<rows::Detail>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let row = rows::detail(&mut tx, id, row_id).await?;
    commit(tx).await?;
    Ok(Json(row))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchTablesQuery {
    pub q: String,
    pub limit: Option<i64>,
}

/// Rows of any table that have these words.
#[utoipa::path(get, operation_id = "searchTables", path = "/api/v1/tables/search", tag = "tables", params(SearchTablesQuery),
    responses((status = 200, body = Vec<Found>), (status = 403, body = Problem)))]
pub async fn search(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    UrlQuery(q): UrlQuery<SearchTablesQuery>,
) -> ApiResult<Json<Vec<Found>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = query::search(&mut tx, &q.q, q.limit.unwrap_or(10)).await?;
    commit(tx).await?;
    Ok(Json(found))
}

#[derive(Default, Deserialize, ToSchema)]
pub struct ExportTableRequest {
    #[serde(flatten)]
    pub filter: Filter,
    #[serde(default)]
    pub sort: Vec<Sort>,
}

/// The rows that match, as a CSV file.
#[utoipa::path(post, operation_id = "exportTable", path = "/api/v1/tables/{id}/export", tag = "tables",
    params(("id" = Uuid, Path)), request_body = ExportTableRequest,
    responses((status = 200, description = "The rows, with the names of the columns first", content_type = "text/csv"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn export(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ExportTableRequest>,
) -> ApiResult<impl IntoResponse> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let body = tables::export::csv(&mut tx, id, req.filter, req.sort).await?;
    commit(tx).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"table.csv\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    ))
}

// ── Views ──────────────────────────────────────────────────────────────────

#[utoipa::path(post, operation_id = "createTableView", path = "/api/v1/tables/{id}/views", tag = "tables",
    params(("id" = Uuid, Path)), request_body = ViewRequest,
    responses((status = 201, body = View), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create_view(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ViewRequest>,
) -> ApiResult<(StatusCode, Json<View>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let view = views::create(&mut tx, id, req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

#[utoipa::path(patch, operation_id = "updateTableView", path = "/api/v1/tables/{id}/views/{view_id}", tag = "tables",
    params(("id" = Uuid, Path), ("view_id" = Uuid, Path)), request_body = ViewRequest,
    responses((status = 200, body = View), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update_view(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, view_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<ViewRequest>,
) -> ApiResult<Json<View>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let view = views::update(&mut tx, id, view_id, req).await?;
    commit(tx).await?;
    Ok(Json(view))
}

#[utoipa::path(delete, operation_id = "deleteTableView", path = "/api/v1/tables/{id}/views/{view_id}", tag = "tables",
    params(("id" = Uuid, Path), ("view_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_view(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, view_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    views::delete(&mut tx, id, view_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The tables and views the caller keeps on their home screen, with how many rows each has.
#[utoipa::path(get, operation_id = "listTablePins", path = "/api/v1/tables/pins", tag = "tables",
    responses((status = 200, body = Vec<Pin>), (status = 403, body = Problem)))]
pub async fn pins(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Pin>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = pins::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all))
}

/// Puts a table, or one of its views, on the caller's home screen, or takes it off.
#[utoipa::path(put, operation_id = "pinTable", path = "/api/v1/tables/{id}/pin", tag = "tables",
    params(("id" = Uuid, Path)), request_body = PinRequest,
    responses((status = 200, body = Vec<Pin>), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem)))]
pub async fn pin(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PinRequest>,
) -> ApiResult<Json<Vec<Pin>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    pins::set(&mut tx, id, req).await?;
    let all = pins::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all))
}

// ── Files ──────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TableFileQuery {
    pub file_name: String,
}

/// Reads a file (CSV, TSV, Excel, or the archive Notion gives; at most 20 MB, as the raw request body) and guesses what each
/// of its columns holds. Nothing is made yet: `startTableImport` does it, within a day.
#[utoipa::path(post, operation_id = "readTableFile", path = "/api/v1/tables/imports", tag = "tables", params(TableFileQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = Received), (status = 403, body = Problem), (status = 413, body = Problem),
        (status = 422, body = Problem)))]
pub async fn receive_file(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    UrlQuery(q): UrlQuery<TableFileQuery>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Received>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = import::receive(&mut tx, &q.file_name, body.to_vec()).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(found)))
}

/// Makes the table, or the columns it lacks, as the person decided; its rows are then written in the background.
#[utoipa::path(post, operation_id = "startTableImport", path = "/api/v1/tables/imports/{id}/start", tag = "tables",
    params(("id" = Uuid, Path)), request_body = Plan,
    responses((status = 202, body = Import), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn start_import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(plan): Json<Plan>,
) -> ApiResult<(StatusCode, Json<Import>)> {
    on(&state)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let started = import::start(&mut tx, scope, id, plan).await?;
    commit(tx).await?;
    Ok((StatusCode::ACCEPTED, Json(started)))
}

/// The caller's imports of the last day, the newest first.
#[utoipa::path(get, operation_id = "listTableImports", path = "/api/v1/tables/imports", tag = "tables",
    responses((status = 200, body = Vec<Import>), (status = 403, body = Problem)))]
pub async fn imports(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Import>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = import::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all))
}

/// How far an import is, and what could not be kept.
#[utoipa::path(get, operation_id = "getTableImport", path = "/api/v1/tables/imports/{id}", tag = "tables",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Import), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get_import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Import>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let one = import::one(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(one))
}

/// Stops an import: the rows already written stay. A file that waits for a decision, and an import that is over, are
/// forgotten.
#[utoipa::path(delete, operation_id = "stopTableImport", path = "/api/v1/tables/imports/{id}", tag = "tables",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn stop_import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    import::cancel(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}
