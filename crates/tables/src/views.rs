//! The ways of looking at a table that were given a name: a grid, columns, a calendar, a chart, with their filters.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::query::{Filter, MeasureOf, Period, Sort};
use crate::{clean, get, lock};

pub const MAX_VIEWS: i64 = 30;
/// How the rows of a table can be drawn, as `CHART_SHAPES` of `packages/client/src/tableChart.ts`.
pub const CHARTS: [&str; 10] = [
    "bars", "stacked", "line", "area", "pie", "donut", "radar", "funnel", "heatmap", "scatter",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = TableViewKind)]
pub enum ViewKind {
    Grid,
    /// One column per choice, as the tasks have.
    Columns,
    Calendar,
    Chart,
}

/// What a view shows. The columns are named by their key; the app leaves out those that are gone.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableViewConfig)]
#[serde(default)]
pub struct Config {
    pub filter: Filter,
    pub sort: Vec<Sort>,
    /// Columns that are not shown.
    pub hidden: Vec<String>,
    /// The columns of `columns` and the bars of `chart`; the groups of `grid`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
    /// The day of a row in `calendar`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// What a chart measures; without it, how many rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measure: Option<MeasureOf>,
    /// The second column of a chart: what is stacked, or compared side by side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split_by: Option<String>,
    /// For `scatter`: the numbers across; those up are what is measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// How a chart is drawn, one of `CHARTS`; without it, `bars`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<String>,
    /// Widths of the columns, in pixels.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub widths: std::collections::BTreeMap<String, u16>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableView)]
pub struct View {
    pub id: Uuid,
    pub name: String,
    pub kind: ViewKind,
    pub config: Config,
    pub position: f64,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TableViewRequest)]
pub struct ViewRequest {
    /// Required when creating.
    pub name: Option<String>,
    /// Required when creating.
    pub kind: Option<ViewKind>,
    pub config: Option<Config>,
    pub position: Option<f64>,
}

type Kept = (Uuid, String, ViewKind, Value, f64);

/// A configuration this version cannot read is an empty one: the table is still there.
fn view((id, name, kind, config, position): Kept) -> View {
    View {
        id,
        name,
        kind,
        config: serde_json::from_value(config).unwrap_or_default(),
        position,
    }
}

pub async fn list(tx: &mut Tx, table: Uuid) -> Result<Vec<View>, Error> {
    let kept: Vec<Kept> = sqlx::query_as(
        "SELECT id, name, kind, config, position FROM data_views WHERE table_id = $1 ORDER BY position, id",
    )
    .bind(table)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(kept.into_iter().map(view).collect())
}

fn config(c: Option<Config>) -> Result<Option<Value>, Error> {
    let Some(c) = c else { return Ok(None) };
    if c.chart.as_deref().is_some_and(|k| !CHARTS.contains(&k)) {
        return Err(Error::field("chart", "invalid"));
    }
    let v = serde_json::to_value(c).map_err(Error::internal)?;
    if v.to_string().len() > 16_000 {
        return Err(Error::field("config", "too_long"));
    }
    Ok(Some(v))
}

pub async fn create(tx: &mut Tx, table: Uuid, req: ViewRequest) -> Result<View, Error> {
    let t = lock(tx, table).await?;
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM data_views WHERE table_id = $1")
        .bind(table)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if there >= MAX_VIEWS {
        return Err(Error::conflict(
            "views",
            "too_many_views",
            "This table has as many views as it can hold.",
        ));
    }
    let kept: Kept = sqlx::query_as(
        "INSERT INTO data_views (id, table_id, tenant_id, workspace_id, name, kind, config, position, created_by)
         VALUES ($1, $2, app_tenant(), $3, $4, $5, $6,
                 coalesce($7, (SELECT coalesce(max(position), 0) + 1 FROM data_views WHERE table_id = $2)), app_user())
         RETURNING id, name, kind, config, position",
    )
    .bind(Uuid::now_v7())
    .bind(table)
    .bind(t.workspace_id)
    .bind(clean("name", req.name.as_deref().unwrap_or(""), 80)?)
    .bind(req.kind.ok_or_else(|| Error::field("kind", "required"))?)
    .bind(config(Some(req.config.unwrap_or_default()))?)
    .bind(req.position)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(view(kept))
}

pub async fn update(tx: &mut Tx, table: Uuid, id: Uuid, req: ViewRequest) -> Result<View, Error> {
    lock(tx, table).await?;
    let name = req.name.as_deref().map(|n| clean("name", n, 80)).transpose()?;
    let kept: Option<Kept> = sqlx::query_as(
        "UPDATE data_views SET name = coalesce($3, name), kind = coalesce($4, kind), config = coalesce($5, config),
             position = coalesce($6, position), updated_at = now()
         WHERE id = $1 AND table_id = $2 RETURNING id, name, kind, config, position",
    )
    .bind(id)
    .bind(table)
    .bind(name)
    .bind(req.kind)
    .bind(config(req.config)?)
    .bind(req.position)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    kept.map(view).ok_or_else(Error::not_found)
}

pub async fn delete(tx: &mut Tx, table: Uuid, id: Uuid) -> Result<(), Error> {
    if !get(tx, table).await?.can_edit {
        return Err(Error::forbidden());
    }
    let gone = sqlx::query("DELETE FROM data_views WHERE id = $1 AND table_id = $2")
        .bind(id)
        .bind(table)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}
