//! What a person keeps of their tables on the home screen: a table or one of its views, and the number it comes to.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::query::{self, Filter, Measure, SummaryRequest};
use crate::value::{Kind, Options, Shape};
use crate::views::{self, ViewKind};
use crate::{fields, find, get};

/// A home screen says a few things at a glance, and counting them stays one light request.
pub const MAX_PINS: i64 = 8;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TablePin)]
pub struct Pin {
    pub table_id: Uuid,
    pub view_id: Option<Uuid>,
    /// Of the view, or of the table.
    pub name: String,
    pub table_name: String,
    pub icon: Option<String>,
    pub color: String,
    /// How many rows it shows.
    pub count: i64,
    /// For a chart that measures something: what it comes to for all its rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<Measured>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TablePinMeasure)]
pub struct Measured {
    pub measure: Measure,
    /// Absent when no row has a number there.
    pub value: Option<f64>,
    /// Of the column, to write the number as it does.
    pub kind: Kind,
    pub options: Options,
}

#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[schema(as = TablePinRequest)]
pub struct PinRequest {
    /// One of the views of the table; without it, every row.
    pub view_id: Option<Uuid>,
    pub pinned: bool,
}

/// Puts a table or a view on the home screen of the caller, or takes it off. Anyone who sees a table may.
pub async fn set(tx: &mut Tx, table: Uuid, req: PinRequest) -> Result<(), Error> {
    get(tx, table).await?;
    if !req.pinned {
        sqlx::query("DELETE FROM data_pins WHERE table_id = $1 AND view_id IS NOT DISTINCT FROM $2")
            .bind(table)
            .bind(req.view_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        return Ok(());
    }
    if let Some(view) = req.view_id
        && !views::list(tx, table).await?.iter().any(|v| v.id == view)
    {
        return Err(Error::not_found());
    }
    // What was put away or can no longer be seen takes no place.
    if list(tx).await?.len() as i64 >= MAX_PINS {
        return Err(Error::conflict(
            "pins",
            "too_many_pins",
            "The home screen has as many tables as it can show.",
        ));
    }
    sqlx::query(
        "INSERT INTO data_pins (id, tenant_id, user_id, table_id, view_id)
         VALUES ($1, app_tenant(), app_user(), $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(table)
    .bind(req.view_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The table, its view, then the name, the icon and the colour of the table.
type Kept = (Uuid, Option<Uuid>, String, Option<String>, String);

/// The caller's pins, in the order they were made, with their numbers. A table put away, or of a space they left, is not
/// among them; it comes back with its table.
pub async fn list(tx: &mut Tx) -> Result<Vec<Pin>, Error> {
    let kept: Vec<Kept> = sqlx::query_as(
        "SELECT t.id, p.view_id, t.name, t.icon, t.color FROM data_pins p JOIN data_tables t ON t.id = p.table_id
         WHERE t.archived_at IS NULL ORDER BY p.created_at, p.id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = Vec::with_capacity(kept.len());
    for (table_id, view_id, table_name, icon, color) in kept {
        let view = match view_id {
            None => None,
            Some(id) => match views::list(tx, table_id).await?.into_iter().find(|v| v.id == id) {
                Some(v) => Some(v),
                None => continue,
            },
        };
        let columns = fields(tx, table_id).await?;
        // The conditions on a column that is gone since are left out, as the screen does.
        let filter = view.as_ref().map_or_else(Filter::default, |v| {
            let mut f = v.config.filter.clone();
            f.conditions.retain(|c| find(&columns, &c.field).is_some());
            f
        });
        let measured = view
            .as_ref()
            .filter(|v| v.kind == ViewKind::Chart)
            .and_then(|v| v.config.measure.clone())
            .and_then(|m| {
                let f = find(&columns, &m.field).filter(|f| f.kind.shape() == Shape::Number)?;
                Some((m, f.clone()))
            });
        let asked = SummaryRequest {
            filter,
            measures: measured.iter().map(|(m, _)| m.clone()).collect(),
            ..SummaryRequest::default()
        };
        // One that can no longer be computed takes nothing away from the others.
        let Ok(summary) = query::summary(tx, table_id, &asked).await else {
            continue;
        };
        out.push(Pin {
            table_id,
            view_id,
            name: view.map_or_else(|| table_name.clone(), |v| v.name),
            table_name,
            icon,
            color,
            count: summary.total.count,
            measured: measured.map(|(m, f)| Measured {
                measure: m.measure,
                value: summary.total.measures.first().copied().flatten(),
                kind: f.kind,
                options: f.options,
            }),
        });
    }
    Ok(out)
}
