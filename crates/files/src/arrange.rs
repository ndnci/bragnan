//! Several files and folders at once, as on the desk of a computer (ADR-0276): move, copy, put in the trash, take out of it,
//! delete for good. All of it is done or none, but for a copy, whose bytes are written one file after the other: what could
//! not be copied is named.

use bragnan_core::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    Download, File, Folder, Limits, Patch, Stores, Upload, delete_forever, download, folder, free_file_name,
    free_folder_name, get, open, restore, restore_folder, room_for, store_upload, trash, trash_folder,
    update, update_folder, writable_workspace,
};
use bragnan_storage::stage::stage;

/// The most files and folders of one action, what is inside the folders of a copy included.
pub const MOST: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ArrangeAction)]
pub enum Action {
    /// To the folder given. To another space: copied there, then put in the trash here.
    Move,
    Copy,
    Trash,
    /// Out of the trash, where it was.
    Restore,
    /// For good, from the trash.
    Delete,
}

/// What to do with a name that is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = WhenTaken)]
pub enum Taken {
    /// The one that comes gets a number.
    KeepBoth,
    /// The one that was there goes to the trash.
    Replace,
    /// The one that comes stays where it is.
    Skip,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = ArrangeFiles)]
pub struct Arrange {
    pub action: Action,
    #[serde(default)]
    pub files: Vec<Uuid>,
    #[serde(default)]
    pub folders: Vec<Uuid>,
    /// Where they go; without one, the root of the space.
    pub folder_id: Option<Uuid>,
    /// The space, for its root; the caller's own without one.
    pub workspace_id: Option<Uuid>,
    /// Without it, nothing is done when a name is taken, and the answer says which.
    pub when_taken: Option<Taken>,
}

/// A name that is already where something goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct TakenName {
    pub name: String,
    pub folder: bool,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
#[schema(as = ArrangedFiles)]
pub struct Arranged {
    /// What was asked for and is done, counted as it was chosen: a folder is one.
    pub done: u32,
    /// Nothing was done: these names are taken, and nobody said what to do then.
    pub taken: Vec<TakenName>,
    /// Files that could not be copied, by name.
    pub failed: Vec<String>,
    /// Those that are there now: what moved, or the copies.
    pub files: Vec<Uuid>,
    pub folders: Vec<Uuid>,
}

/// Where things go.
#[derive(Clone, Copy)]
struct Place {
    space: Uuid,
    folder: Option<Uuid>,
}

async fn place(tx: &mut Tx, ask: &Arrange) -> Result<Place, Error> {
    let Some(id) = ask.folder_id else {
        return Ok(Place {
            space: writable_workspace(tx, ask.workspace_id).await?,
            folder: None,
        });
    };
    let to = folder(tx, id).await?;
    if to.deleted_at.is_some() {
        return Err(Error::field("folder_id", "invalid"));
    }
    Ok(Place {
        space: writable_workspace(tx, Some(to.workspace_id)).await?,
        folder: Some(id),
    })
}

/// The file or the folder of that name in `to`.
async fn there(tx: &mut Tx, to: Place, name: &str, is_folder: bool) -> Result<Option<Uuid>, Error> {
    let sql = if is_folder {
        "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NOT DISTINCT FROM $2
            AND lower(name) = lower($3) AND deleted_at IS NULL"
    } else {
        "SELECT id FROM files WHERE workspace_id = $1 AND folder_id IS NOT DISTINCT FROM $2
            AND lower(name) = lower($3) AND deleted_at IS NULL"
    };
    sqlx::query_scalar(sql)
        .bind(to.space)
        .bind(to.folder)
        .bind(name)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// The name something takes in `to`, or nothing when it stays where it is.
async fn name_in(
    tx: &mut Tx,
    to: Place,
    name: &str,
    is_folder: bool,
    when: Taken,
) -> Result<Option<String>, Error> {
    let Some(other) = there(tx, to, name, is_folder).await? else {
        return Ok(Some(name.to_owned()));
    };
    match when {
        Taken::Skip => Ok(None),
        Taken::Replace => {
            if is_folder {
                trash_folder(tx, other).await?;
            } else {
                trash(tx, other).await?;
            }
            Ok(Some(name.to_owned()))
        }
        Taken::KeepBoth => Ok(Some(if is_folder {
            free_folder_name(tx, to.space, to.folder, name).await?
        } else {
            free_file_name(tx, to.space, to.folder, name, None).await?
        })),
    }
}

/// Whether `to` is one of these folders, or inside one: it cannot go into itself.
async fn into_itself(tx: &mut Tx, to: Place, folders: &[Uuid]) -> Result<bool, Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE up AS (
             SELECT id, parent_id, 0 AS depth FROM folders WHERE id = $1
             UNION ALL SELECT p.id, p.parent_id, up.depth + 1 FROM folders p JOIN up ON p.id = up.parent_id WHERE up.depth < 64)
         SELECT EXISTS (SELECT 1 FROM up WHERE id = ANY ($2))",
    )
    .bind(to.folder)
    .bind(folders)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// What was chosen, read as the person may read it. What is inside a chosen folder goes with it, once.
async fn chosen(tx: &mut Tx, ask: &Arrange) -> Result<(Vec<File>, Vec<Folder>), Error> {
    if ask.files.len() + ask.folders.len() > MOST {
        return Err(Error::field("files", "too_many_files"));
    }
    if ask.files.is_empty() && ask.folders.is_empty() {
        return Err(Error::field("files", "required"));
    }
    let mut folders = Vec::with_capacity(ask.folders.len());
    for id in &ask.folders {
        let d = folder(tx, *id).await?;
        let above = Place {
            space: d.workspace_id,
            folder: d.parent_id,
        };
        if !into_itself(tx, above, &ask.folders).await? {
            folders.push(d);
        }
    }
    let mut files = Vec::with_capacity(ask.files.len());
    for id in &ask.files {
        let f = get(tx, *id).await?;
        let at = Place {
            space: f.workspace_id,
            folder: f.folder_id,
        };
        if !into_itself(tx, at, &ask.folders).await? {
            files.push(f);
        }
    }
    Ok((files, folders))
}

/// Does what was asked with all of them.
pub async fn arrange(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    ask: &Arrange,
    limits: Limits,
) -> Result<Arranged, Error> {
    let mut tx = db.scoped(scope).await?;
    let (files, folders) = chosen(&mut tx, ask).await?;
    let mut done = Arranged::default();
    match ask.action {
        Action::Trash => {
            for d in &folders {
                trash_folder(&mut tx, d.id).await?;
            }
            for f in &files {
                trash(&mut tx, f.id).await?;
            }
        }
        Action::Restore => {
            for d in &folders {
                done.folders.push(restore_folder(&mut tx, d.id).await?.id);
            }
            for f in &files {
                done.files.push(restore(&mut tx, f.id).await?.id);
            }
        }
        Action::Delete => {
            for d in &folders {
                delete_folder(&mut tx, d).await?;
            }
            for f in &files {
                delete_forever(&mut tx, f.id).await?;
            }
        }
        Action::Move | Action::Copy => {
            if files.iter().any(|f| f.deleted_at.is_some()) || folders.iter().any(|d| d.deleted_at.is_some())
            {
                return Err(Error::field("files", "in_trash"));
            }
            let to = place(&mut tx, ask).await?;
            if into_itself(&mut tx, to, &ask.folders).await? {
                return Err(Error::field("folder_id", "cycle"));
            }
            return goes(db, stores, scope, ask, limits, tx, to, files, folders).await;
        }
    }
    tx.commit().await.map_err(db_err)?;
    done.done = u32::try_from(files.len() + folders.len()).unwrap_or(u32::MAX);
    Ok(done)
}

/// Deletes a trashed folder and what went to the trash with it, for good.
async fn delete_folder(tx: &mut Tx, d: &Folder) -> Result<(), Error> {
    writable_workspace(tx, Some(d.workspace_id))
        .await
        .map_err(|_| Error::forbidden())?;
    if d.deleted_at.is_none() {
        return Err(Error::field("folders", "not_in_trash"));
    }
    // Its files first: the bytes of their versions are then removed from the store.
    sqlx::query(
        "WITH RECURSIVE tree AS (SELECT id FROM folders WHERE id = $1
                                 UNION ALL SELECT c.id FROM folders c JOIN tree t ON c.parent_id = t.id)
         DELETE FROM files WHERE folder_id IN (SELECT id FROM tree)",
    )
    .bind(d.id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("DELETE FROM folders WHERE id = $1")
        .bind(d.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn goes(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    ask: &Arrange,
    limits: Limits,
    mut tx: Tx,
    to: Place,
    files: Vec<File>,
    folders: Vec<Folder>,
) -> Result<Arranged, Error> {
    let copy = ask.action == Action::Copy;
    let here = |space: Uuid, at: Option<Uuid>| space == to.space && at == to.folder;
    // Copied where it is, it is a second one: its name is its own business.
    let mut taken = Vec::new();
    if ask.when_taken.is_none() {
        for d in folders.iter().filter(|d| !here(d.workspace_id, d.parent_id)) {
            if there(&mut tx, to, &d.name, true).await?.is_some() {
                taken.push(TakenName {
                    name: d.name.clone(),
                    folder: true,
                });
            }
        }
        for f in files.iter().filter(|f| !here(f.workspace_id, f.folder_id)) {
            if there(&mut tx, to, &f.name, false).await?.is_some() {
                taken.push(TakenName {
                    name: f.name.clone(),
                    folder: false,
                });
            }
        }
    }
    if !taken.is_empty() {
        return Ok(Arranged {
            taken,
            ..Arranged::default()
        });
    }
    let when = |space, at| {
        if here(space, at) {
            Taken::KeepBoth
        } else {
            ask.when_taken.unwrap_or(Taken::KeepBoth)
        }
    };
    let mut done = Arranged::default();
    let mut copies = Vec::new();
    let mut leaves: (Vec<Uuid>, Vec<Uuid>) = Default::default();
    for d in folders {
        if !copy && here(d.workspace_id, d.parent_id) {
            continue;
        }
        // Read before anything is made: a folder copied next to itself does not hold its own copy.
        let away = copy || d.workspace_id != to.space;
        let inside = if away {
            inside(&mut tx, d.id).await?
        } else {
            Inside::default()
        };
        let Some(name) = name_in(&mut tx, to, &d.name, true, when(d.workspace_id, d.parent_id)).await? else {
            continue;
        };
        if away {
            if !copy {
                writable_workspace(&mut tx, Some(d.workspace_id))
                    .await
                    .map_err(|_| Error::forbidden())?;
                leaves.1.push(d.id);
            }
            let made = crate::create_folder(&mut tx, Some(to.space), to.folder, &name)
                .await?
                .id;
            copies.extend(remake(&mut tx, d.id, made, inside).await?);
            done.folders.push(made);
        } else {
            done.folders.push(
                update_folder(&mut tx, d.id, Some(&name), Some(to.folder))
                    .await?
                    .id,
            );
        }
        done.done += 1;
    }
    for f in files {
        if !copy && here(f.workspace_id, f.folder_id) {
            continue;
        }
        let away = copy || f.workspace_id != to.space;
        if away && !copy && !f.can_edit {
            return Err(Error::forbidden());
        }
        let Some(name) = name_in(&mut tx, to, &f.name, false, when(f.workspace_id, f.folder_id)).await?
        else {
            continue;
        };
        if away {
            if !copy {
                leaves.0.push(f.id);
            }
            copies.push(Copied {
                from: f.id,
                name,
                to: to.folder,
                tags: f.tags,
                size: f.size,
                chosen: true,
            });
        } else {
            let patch = Patch {
                name: Some(name),
                folder_id: Some(to.folder),
                tags: None,
            };
            done.files.push(update(&mut tx, f.id, &patch).await?.id);
        }
        done.done += 1;
    }
    if copies.len() > MOST {
        return Err(Error::field("files", "too_many_files"));
    }
    room_for(&mut tx, limits.default_quota, copies.iter().map(|c| c.size).sum()).await?;
    tx.commit().await.map_err(db_err)?;

    for c in copies {
        match one(db, stores, scope, &c, to, limits).await {
            Ok(id) if c.chosen => done.files.push(id),
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "a file was not copied");
                done.failed.push(c.name);
            }
        }
    }
    // What was to leave stays when some of it did not arrive.
    if done.failed.is_empty() && !(leaves.0.is_empty() && leaves.1.is_empty()) {
        let mut tx = db.scoped(scope).await?;
        for id in leaves.1 {
            trash_folder(&mut tx, id).await?;
        }
        for id in leaves.0 {
            trash(&mut tx, id).await?;
        }
        tx.commit().await.map_err(db_err)?;
    }
    Ok(done)
}

/// A file to write again somewhere else.
struct Copied {
    from: Uuid,
    name: String,
    to: Option<Uuid>,
    tags: Vec<String>,
    size: i64,
    /// Chosen itself, not found in a chosen folder.
    chosen: bool,
}

/// What a folder holds: its folders from the top down, and its files.
#[derive(Default)]
struct Inside {
    folders: Vec<(Uuid, Uuid, String)>,
    files: Vec<(Uuid, Uuid, String, Vec<String>, i64)>,
}

async fn inside(tx: &mut Tx, id: Uuid) -> Result<Inside, Error> {
    let most = i64::try_from(MOST).unwrap_or(i64::MAX);
    let folders: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "WITH RECURSIVE tree AS (
             SELECT id, parent_id, name, 0 AS depth FROM folders WHERE parent_id = $1 AND deleted_at IS NULL
             UNION ALL SELECT c.id, c.parent_id, c.name, t.depth + 1 FROM folders c JOIN tree t ON c.parent_id = t.id
                        WHERE c.deleted_at IS NULL AND t.depth < 64)
         SELECT id, parent_id, name FROM tree ORDER BY depth, id LIMIT $2 + 1",
    )
    .bind(id)
    .bind(most)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut all: Vec<Uuid> = folders.iter().map(|(id, _, _)| *id).collect();
    all.push(id);
    let files = sqlx::query_as(
        "SELECT id, folder_id, name, tags, size FROM files WHERE folder_id = ANY ($1) AND deleted_at IS NULL
         ORDER BY id LIMIT $2 + 1",
    )
    .bind(&all)
    .bind(most)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let found = Inside { folders, files };
    if found.folders.len() + found.files.len() > MOST {
        return Err(Error::field("files", "too_many_files"));
    }
    Ok(found)
}

/// Makes the folders of `from` again under `made`; returns the files to write in them.
async fn remake(tx: &mut Tx, from: Uuid, made: Uuid, inside: Inside) -> Result<Vec<Copied>, Error> {
    let mut now = std::collections::HashMap::from([(from, made)]);
    for (id, parent, name) in inside.folders {
        let under = now.get(&parent).copied().unwrap_or(made);
        now.insert(id, crate::create_folder(tx, None, Some(under), &name).await?.id);
    }
    Ok(inside
        .files
        .into_iter()
        .map(|(id, at, name, tags, size)| Copied {
            from: id,
            name,
            to: Some(now.get(&at).copied().unwrap_or(made)),
            tags,
            size,
            chosen: false,
        })
        .collect())
}

/// Writes the current version of a file again, as a new file.
async fn one(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    c: &Copied,
    to: Place,
    limits: Limits,
) -> Result<Uuid, Error> {
    let mut tx = db.scoped(scope).await?;
    let d: Download = download(&mut tx, c.from, None).await?;
    tx.commit().await.map_err(db_err)?;
    let bytes = open(stores, db.system(), &d).await?;
    let most = u64::try_from(d.size).unwrap_or(0);
    let staged = stage(&stores.staging_dir(), bytes, most)
        .await
        .map_err(crate::backends::store_err)?;
    let up = Upload {
        workspace_id: Some(to.space),
        folder_id: c.to,
        name: c.name.clone(),
        provenance: Some(json!({ "source": "copy" })),
        as_it_is: true,
        ..Upload::default()
    };
    let stored = store_upload(db, stores, scope, &up, &staged, limits).await;
    staged.discard().await;
    let id = stored?.id;
    if !c.tags.is_empty() {
        let mut tx = db.scoped(scope).await?;
        let patch = Patch {
            tags: Some(c.tags.clone()),
            ..Patch::default()
        };
        update(&mut tx, id, &patch).await?;
        tx.commit().await.map_err(db_err)?;
    }
    Ok(id)
}
