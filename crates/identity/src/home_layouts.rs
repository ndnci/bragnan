//! The arrangements of the home screen a person made (ADR-0259).

use bragnan_core::{error::Error, layouts};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::Serialize;
use uuid::Uuid;

/// The most one person keeps.
pub const MAX_LAYOUTS: i64 = 20;
const MAX_NAME: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct HomeLayout {
    pub id: Uuid,
    pub name: String,
    /// `flow=thread,list=left,…`: every setting of `contracts/layouts.json` (`made`), in its order.
    pub settings: String,
}

pub async fn list(tx: &mut Tx) -> Result<Vec<HomeLayout>, Error> {
    sqlx::query_as(
        "SELECT id, name, settings FROM home_layouts WHERE user_id = app_user() ORDER BY created_at",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

fn checked(name: &str, settings: &str) -> Result<(String, String), Error> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::field("name", "required"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(Error::field("name", "too_long"));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    let settings = layouts::made(settings).ok_or_else(|| Error::field("settings", "invalid"))?;
    Ok((name, settings))
}

/// Refuses one that is there already, and says under which name.
async fn once(tx: &mut Tx, own: Option<Uuid>, name: &str, settings: &str) -> Result<(), Error> {
    for there in list(tx).await?.iter().filter(|l| Some(l.id) != own) {
        if there.settings == settings {
            return Err(Error::conflict("settings", "exists", there.name.clone()));
        }
        if there.name.to_lowercase() == name.to_lowercase() {
            return Err(Error::field("name", "taken"));
        }
    }
    Ok(())
}

pub async fn create(db: &Db, scope: Scope, name: &str, settings: &str) -> Result<HomeLayout, Error> {
    let (name, settings) = checked(name, settings)?;
    let mut tx = db.scoped(scope).await?;
    // Two windows at the same time: one after the other.
    sqlx::query("SELECT 1 FROM users WHERE id = app_user() FOR NO KEY UPDATE")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    once(&mut tx, None, &name, &settings).await?;
    if list(&mut tx).await?.len() as i64 >= MAX_LAYOUTS {
        return Err(Error::field("name", "too_many"));
    }
    let made = sqlx::query_as(
        "INSERT INTO home_layouts (tenant_id, user_id, name, settings)
         VALUES (app_tenant(), app_user(), $1, $2) RETURNING id, name, settings",
    )
    .bind(&name)
    .bind(&settings)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(made)
}

pub async fn update(
    db: &Db,
    scope: Scope,
    id: Uuid,
    name: &str,
    settings: &str,
) -> Result<HomeLayout, Error> {
    let (name, settings) = checked(name, settings)?;
    let mut tx = db.scoped(scope).await?;
    once(&mut tx, Some(id), &name, &settings).await?;
    let made = sqlx::query_as(
        "UPDATE home_layouts SET name = $2, settings = $3, updated_at = now()
         WHERE id = $1 AND user_id = app_user() RETURNING id, name, settings",
    )
    .bind(id)
    .bind(&name)
    .bind(&settings)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(made)
}

/// Deletes it; where it was chosen, the one of the instance comes back.
pub async fn delete(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let gone = sqlx::query("DELETE FROM home_layouts WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if gone == 0 {
        return Err(Error::not_found());
    }
    for (name, follows) in [("layout", layouts::INSTANCE), ("layout_phone", layouts::SAME)] {
        sqlx::query(
            "UPDATE users SET preferences = jsonb_set(preferences, ARRAY[$1], to_jsonb($2::text))
             WHERE id = app_user() AND preferences ->> $1 = $3",
        )
        .bind(name)
        .bind(follows)
        .bind(format!("own:{id}"))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)
}

/// Whether what a person chooses is there: one of the list, or one they made.
pub(crate) async fn chosen(tx: &mut Tx, field: &str, choice: Option<&str>) -> Result<(), Error> {
    let Some(id) = choice.and_then(layouts::own) else {
        return Ok(());
    };
    let there = match Uuid::parse_str(id) {
        Ok(id) => list(tx).await?.iter().any(|l| l.id == id),
        Err(_) => false,
    };
    if there {
        Ok(())
    } else {
        Err(Error::field(field, "invalid"))
    }
}
