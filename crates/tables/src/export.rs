//! A table as a CSV file that a spreadsheet opens: the names of the columns, then the rows as people read them.

use bragnan_core::error::Error;
use bragnan_db::Tx;
use uuid::Uuid;

use crate::query::{Filter, MAX_PAGE, Query, Sort, find_rows};
use crate::value::{self, Shape};
use crate::{Field, fields};

/// A spreadsheet runs a text that begins like a formula: an apostrophe keeps it a text.
fn safe(s: String) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s
    }
}

pub async fn csv(tx: &mut Tx, table: Uuid, filter: Filter, sort: Vec<Sort>) -> Result<Vec<u8>, Error> {
    let columns: Vec<Field> = fields(tx, table).await?;
    let mut w = ::csv::Writer::from_writer(Vec::new());
    w.write_record(columns.iter().map(|f| safe(f.name.clone())))
        .map_err(Error::internal)?;
    let mut query = Query {
        filter,
        sort,
        limit: Some(MAX_PAGE),
        offset: 0,
    };
    loop {
        let page = find_rows(tx, table, &query).await?;
        for row in &page.rows {
            w.write_record(columns.iter().map(|f| {
                let said = row
                    .cells
                    .get(&f.key)
                    .map(|v| value::shown(f, v, &page.labels))
                    .unwrap_or_default();
                // A negative number stays a number.
                if f.kind.shape() == Shape::Number {
                    said
                } else {
                    safe(said)
                }
            }))
            .map_err(Error::internal)?;
        }
        query.offset += MAX_PAGE;
        if query.offset >= page.total || page.rows.is_empty() {
            break;
        }
    }
    w.into_inner().map_err(Error::internal)
}
