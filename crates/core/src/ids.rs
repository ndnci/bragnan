//! Identifier helpers. Time-ordered UUIDv7 keep B-tree indexes compact.

use uuid::Uuid;

pub fn new_id() -> Uuid {
    Uuid::now_v7()
}
