//! Entities, typed relations and the knowledge graph view.
//!
//! The graph is built from real data only: entities (people, projects, places...), contexts and
//! documents, linked by typed relations, by co-mentions in the same memory and by membership in a
//! context. Every node and edge goes through row-level security, and an edge is returned only when
//! both of its ends are visible to the caller.

use std::collections::{HashMap, HashSet, VecDeque};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub const ENTITY_KINDS: [&str; 8] = [
    "person",
    "project",
    "topic",
    "organization",
    "place",
    "document",
    "event",
    "thing",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRef {
    pub name: String,
    /// One of [`ENTITY_KINDS`]; defaults to `thing`.
    #[serde(default = "default_kind")]
    pub kind: String,
}

fn default_kind() -> String {
    "thing".into()
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Entity {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub description: Option<String>,
    pub context_id: Option<Uuid>,
    pub author: String,
    pub shared: bool,
    pub owned: bool,
    /// Memories that mention it.
    pub mentions: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

const ENTITY_COLUMNS: &str = "e.id, e.kind::text AS kind, e.name, e.aliases, e.description, e.context_id, e.author,
    e.shared, (e.user_id = app_user()) AS owned,
    (SELECT count(*) FROM memory_mentions mm WHERE mm.entity_id = e.id) AS mentions, e.created_at, e.updated_at";

fn clean_name(name: &str) -> Result<String, Error> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 200 {
        return Err(Error::field("name", "length"));
    }
    Ok(name)
}

fn check_kind(kind: &str) -> Result<(), Error> {
    if ENTITY_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(Error::field("kind", "invalid"))
    }
}

/// Finds the caller's entity with this name (or alias) and kind, or creates it.
pub async fn ensure_entity(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    r: &EntityRef,
    author: &str,
) -> Result<Uuid, Error> {
    let name = clean_name(&r.name)?;
    check_kind(&r.kind)?;
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM entities
         WHERE user_id = app_user() AND kind = $2::entity_kind
           AND (lower(name) = lower($1) OR lower($1) = ANY (SELECT lower(a) FROM unnest(aliases) a))
         ORDER BY created_at LIMIT 1",
    )
    .bind(&name)
    .bind(&r.kind)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(id) = found {
        return Ok(id);
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO entities (id, tenant_id, workspace_id, user_id, kind, name, author)
         VALUES ($1, $2, $3, $4, $5::entity_kind, $6, $7)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(&r.kind)
    .bind(&name)
    .bind(author)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if r.kind == "person" {
        crate::people::ensure_row(tx, scope, id, &name).await?;
    }
    Ok(id)
}

pub async fn get_entity(tx: &mut Tx, id: Uuid) -> Result<Entity, Error> {
    sqlx::query_as::<_, Entity>(sqlx::AssertSqlSafe(format!(
        "SELECT {ENTITY_COLUMNS} FROM entities e WHERE e.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn entities_of(tx: &mut Tx, memory_id: Uuid) -> Result<Vec<Entity>, Error> {
    sqlx::query_as::<_, Entity>(sqlx::AssertSqlSafe(format!(
        "SELECT {ENTITY_COLUMNS} FROM entities e JOIN memory_mentions mm ON mm.entity_id = e.id
         WHERE mm.memory_id = $1 ORDER BY e.name"
    )))
    .bind(memory_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn list_entities(
    tx: &mut Tx,
    kind: Option<&str>,
    q: Option<&str>,
    limit: i64,
) -> Result<Vec<Entity>, Error> {
    sqlx::query_as::<_, Entity>(sqlx::AssertSqlSafe(format!(
        "SELECT {ENTITY_COLUMNS} FROM entities e
         WHERE ($1::text IS NULL OR e.kind::text = $1)
           AND ($2::text IS NULL OR lower(e.name) LIKE '%' || lower($2) || '%'
                OR similarity(lower(e.name), lower($2)) > 0.3)
         ORDER BY e.updated_at DESC LIMIT $3"
    )))
    .bind(kind)
    .bind(q.map(str::trim).filter(|s| !s.is_empty()))
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Default)]
pub struct EntityPatch {
    pub name: Option<String>,
    pub aliases: Option<Vec<String>>,
    pub description: Option<Option<String>>,
    pub shared: Option<bool>,
}

pub async fn update_entity(tx: &mut Tx, id: Uuid, p: EntityPatch) -> Result<Entity, Error> {
    let cur = get_entity(tx, id).await?;
    if !cur.owned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only its owner can change this.",
        ));
    }
    let name = p.name.as_deref().map(clean_name).transpose()?;
    let aliases = match p.aliases {
        Some(a) => {
            if a.len() > 20 {
                return Err(Error::field("aliases", "too_many"));
            }
            Some(a.iter().map(|x| clean_name(x)).collect::<Result<Vec<_>, _>>()?)
        }
        None => None,
    };
    if let Some(Some(d)) = &p.description
        && d.chars().count() > 2000
    {
        return Err(Error::field("description", "too_long"));
    }
    sqlx::query(
        "UPDATE entities SET name = coalesce($2, name), aliases = coalesce($3, aliases),
                description = CASE WHEN $4 THEN $5 ELSE description END,
                shared = coalesce($6, shared), author = 'user', updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(aliases)
    .bind(p.description.is_some())
    .bind(p.description.flatten())
    .bind(p.shared)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_entity(tx, id).await
}

/// Deletes an entity with its relations, person card and the memories about it (their subject).
pub async fn delete_entity(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let cur = get_entity(tx, id).await?;
    if !cur.owned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only its owner can delete this.",
        ));
    }
    let items: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM memory_items WHERE subject_id = $1")
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    for item in items {
        crate::forget::forget_item(tx, item).await?;
    }
    sqlx::query("DELETE FROM entities WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Relation {
    pub id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub kind: String,
    pub status: String,
    pub confidence: f32,
    pub memory_id: Option<Uuid>,
}

#[allow(clippy::too_many_arguments)]
pub async fn relate(
    tx: &mut Tx,
    scope: Scope,
    from_id: Uuid,
    to_id: Uuid,
    kind: &str,
    status: &str,
    memory_id: Option<Uuid>,
    source_id: Option<Uuid>,
) -> Result<Relation, Error> {
    let kind = kind.trim().to_lowercase().replace([' ', '-'], "_");
    if kind.is_empty() || kind.len() > 40 || !kind.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return Err(Error::field("kind", "invalid"));
    }
    if from_id == to_id {
        return Err(Error::field("to_id", "self"));
    }
    sqlx::query_as::<_, Relation>(
        "INSERT INTO relations (id, tenant_id, user_id, from_id, to_id, kind, status, memory_id, source_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7::memory_status, $8, $9)
         ON CONFLICT (from_id, to_id, kind) DO UPDATE SET status = EXCLUDED.status
         RETURNING id, from_id, to_id, kind, status::text AS status, confidence, memory_id",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(from_id)
    .bind(to_id)
    .bind(&kind)
    .bind(status)
    .bind(memory_id)
    .bind(source_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn delete_relation(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM relations WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 { Err(Error::not_found()) } else { Ok(()) }
}

// ── Graph view ──────────────────────────────────────────────────────────────

/// Upper bound on nodes returned (the rest is counted, not sent).
pub const MAX_NODES: usize = 400;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Node {
    pub id: Uuid,
    /// An entity kind, `context` or `document`.
    pub kind: String,
    pub label: String,
    /// Importance for sizing: mentions, messages or chunks.
    pub weight: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Edge {
    pub from: Uuid,
    pub to: Uuid,
    /// A relation kind, `mentioned_with`, `in_context` or `mentions`.
    pub kind: String,
    pub weight: i64,
    /// Present for typed relations (they can be deleted).
    pub relation_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Nodes left out because of the limit, by kind.
    pub hidden: HashMap<String, i64>,
}

#[derive(Debug, Clone, Default)]
pub struct GraphQuery {
    /// Local view: nodes within `depth` steps of this node.
    pub center: Option<Uuid>,
    pub depth: usize,
    /// Only these node kinds.
    pub kinds: Vec<String>,
    pub limit: usize,
}

pub async fn graph(tx: &mut Tx, q: &GraphQuery) -> Result<Graph, Error> {
    let mut nodes: Vec<Node> = Vec::new();
    let rows: Vec<(Uuid, String, String, i64)> = sqlx::query_as(
        "SELECT e.id, e.kind::text, e.name, (SELECT count(*) FROM memory_mentions mm WHERE mm.entity_id = e.id) + 1
         FROM entities e ORDER BY 4 DESC, e.updated_at DESC LIMIT 2000",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    nodes.extend(rows.into_iter().map(|(id, kind, label, weight)| Node {
        id,
        kind,
        label,
        weight,
    }));
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT id, title, message_count::bigint + 1 FROM contexts WHERE merged_into IS NULL AND archived_at IS NULL
         ORDER BY last_active_at DESC LIMIT 500",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    nodes.extend(rows.into_iter().map(|(id, label, weight)| Node {
        id,
        kind: "context".into(),
        label,
        weight,
    }));
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT s.id, s.title, (SELECT count(*) FROM chunks c WHERE c.source_id = s.id) + 1
         FROM sources s WHERE s.status = 'indexed' ORDER BY s.created_at DESC LIMIT 500",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    nodes.extend(rows.into_iter().map(|(id, label, weight)| Node {
        id,
        kind: "document".into(),
        label,
        weight,
    }));

    let mut edges: Vec<Edge> = Vec::new();
    let rows: Vec<(Uuid, Uuid, Uuid, String)> =
        sqlx::query_as("SELECT id, from_id, to_id, kind FROM relations LIMIT 5000")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    edges.extend(rows.into_iter().map(|(id, from, to, kind)| Edge {
        from,
        to,
        kind,
        weight: 1,
        relation_id: Some(id),
    }));
    let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT a.entity_id, b.entity_id, count(*) FROM memory_mentions a
         JOIN memory_mentions b ON a.memory_id = b.memory_id AND a.entity_id < b.entity_id
         GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 5000",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    edges.extend(rows.into_iter().map(|(from, to, weight)| Edge {
        from,
        to,
        kind: "mentioned_with".into(),
        weight,
        relation_id: None,
    }));
    // What belongs to a topic: what its memories are about, and the documents added to it.
    let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT x.id, x.context_id, count(*) FROM (
             SELECT id, context_id FROM entities WHERE context_id IS NOT NULL
             UNION ALL
             SELECT mm.entity_id, m.context_id FROM memory_items m
             JOIN memory_mentions mm ON mm.memory_id = m.id
             WHERE m.context_id IS NOT NULL AND m.superseded_at IS NULL
             UNION ALL
             SELECT id, context_id FROM sources WHERE context_id IS NOT NULL AND status = 'indexed'
         ) x GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 5000",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    edges.extend(rows.into_iter().map(|(from, to, weight)| Edge {
        from,
        to,
        kind: "in_context".into(),
        weight,
        relation_id: None,
    }));
    let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT m.source_id, mm.entity_id, count(*) FROM memory_items m
         JOIN memory_mentions mm ON mm.memory_id = m.id
         WHERE m.source_id IS NOT NULL AND m.superseded_at IS NULL GROUP BY 1, 2 LIMIT 5000",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    edges.extend(rows.into_iter().map(|(from, to, weight)| Edge {
        from,
        to,
        kind: "mentions".into(),
        weight,
        relation_id: None,
    }));

    Ok(shape(nodes, edges, q))
}

/// Applies the kind filter, the local view and the node limit; drops edges with a missing end.
pub fn shape(mut nodes: Vec<Node>, edges: Vec<Edge>, q: &GraphQuery) -> Graph {
    if !q.kinds.is_empty() {
        nodes.retain(|n| q.kinds.contains(&n.kind) || Some(n.id) == q.center);
    }
    let visible: HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    let mut edges: Vec<Edge> = edges
        .into_iter()
        .filter(|e| visible.contains(&e.from) && visible.contains(&e.to))
        .collect();
    if let Some(center) = q.center.filter(|c| visible.contains(c)) {
        let mut adj: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for e in &edges {
            adj.entry(e.from).or_default().push(e.to);
            adj.entry(e.to).or_default().push(e.from);
        }
        let mut seen = HashSet::from([center]);
        let mut queue = VecDeque::from([(center, 0)]);
        while let Some((n, d)) = queue.pop_front() {
            if d >= q.depth.max(1) {
                continue;
            }
            for m in adj.get(&n).into_iter().flatten() {
                if seen.insert(*m) {
                    queue.push_back((*m, d + 1));
                }
            }
        }
        nodes.retain(|n| seen.contains(&n.id));
    }
    let limit = if q.limit == 0 {
        MAX_NODES
    } else {
        q.limit.min(MAX_NODES)
    };
    // Keep the centre, then the heaviest nodes.
    nodes.sort_by(|a, b| {
        (Some(b.id) == q.center)
            .cmp(&(Some(a.id) == q.center))
            .then(b.weight.cmp(&a.weight))
    });
    let mut hidden: HashMap<String, i64> = HashMap::new();
    for n in nodes.iter().skip(limit) {
        *hidden.entry(n.kind.clone()).or_default() += 1;
    }
    nodes.truncate(limit);
    let kept: HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    edges.retain(|e| kept.contains(&e.from) && kept.contains(&e.to));
    Graph { nodes, edges, hidden }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn node(n: u128, kind: &str, weight: i64) -> Node {
        Node {
            id: Uuid::from_u128(n),
            kind: kind.into(),
            label: format!("n{n}"),
            weight,
        }
    }

    fn edge(a: u128, b: u128) -> Edge {
        Edge {
            from: Uuid::from_u128(a),
            to: Uuid::from_u128(b),
            kind: "knows".into(),
            weight: 1,
            relation_id: None,
        }
    }

    #[test]
    fn local_view_keeps_neighbours_within_depth() {
        let nodes = vec![
            node(1, "person", 1),
            node(2, "person", 1),
            node(3, "project", 1),
            node(4, "place", 9),
        ];
        let edges = vec![edge(1, 2), edge(2, 3), edge(3, 4)];
        let g = shape(
            nodes,
            edges,
            &GraphQuery {
                center: Some(Uuid::from_u128(1)),
                depth: 2,
                ..Default::default()
            },
        );
        let ids: HashSet<u128> = g.nodes.iter().map(|n| n.id.as_u128()).collect();
        assert_eq!(ids, HashSet::from([1, 2, 3]));
        assert_eq!(g.edges.len(), 2);
    }

    #[test]
    fn edges_to_invisible_nodes_are_dropped_and_limits_counted() {
        let nodes = vec![node(1, "person", 5), node(2, "context", 1), node(3, "person", 3)];
        // Node 9 is not visible to the caller: its edge must not leak.
        let edges = vec![edge(1, 9), edge(1, 3)];
        let g = shape(
            nodes,
            edges,
            &GraphQuery {
                limit: 2,
                ..Default::default()
            },
        );
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.hidden.get("context"), Some(&1));
        assert_eq!(g.edges.len(), 1);
        let g = shape(
            vec![node(1, "person", 5), node(2, "context", 1)],
            vec![edge(1, 2)],
            &GraphQuery {
                kinds: vec!["person".into()],
                ..Default::default()
            },
        );
        assert_eq!(g.nodes.len(), 1);
        assert!(g.edges.is_empty());
    }
}
