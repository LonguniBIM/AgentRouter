//! `logicalDigest` (SPEC §6.7): SHA-256 over each table in a fixed order, each row's columns in
//! schema order serialized as canonical JSON, rows sorted by primary key. Independent of the
//! SQLite page layout, so `stage.db` (no constraints) and `new.db` (full schema) holding the
//! same rows give the same digest.

use crate::fsutil::hex;
use crate::schema::{self, TABLES};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use sha2::{Digest, Sha256};

fn canonical(v: ValueRef<'_>) -> serde_json::Value {
    match v {
        ValueRef::Null => serde_json::Value::Null,
        ValueRef::Integer(i) => serde_json::Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        ValueRef::Text(t) => serde_json::Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => serde_json::json!({ "blob": hex(b) }),
    }
}

/// Digest of the tables of `schema_name` (`main`, or an attached name). The column list is
/// the live schema's, so both databases are read the same way.
pub fn logical_digest(conn: &Connection, schema_name: &str) -> rusqlite::Result<String> {
    let mut h = Sha256::new();
    for (table, cols) in schema::live_columns() {
        debug_assert!(TABLES.contains(&table));
        let names: Vec<&str> = cols.iter().map(|(c, _)| c.as_str()).collect();
        let order = schema::primary_key(table).join(", ");
        let sql = format!(
            "SELECT {} FROM {schema_name}.{table} ORDER BY {order}",
            names.join(", ")
        );
        h.update(table.as_bytes());
        h.update(b"\n");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let mut arr = Vec::with_capacity(names.len());
            for i in 0..names.len() {
                arr.push(canonical(r.get_ref(i)?));
            }
            h.update(serde_json::Value::Array(arr).to_string().as_bytes());
            h.update(b"\n");
        }
    }
    Ok(hex(&h.finalize()))
}

/// Row count per table.
pub fn row_counts(conn: &Connection, schema_name: &str) -> rusqlite::Result<Vec<(String, i64)>> {
    TABLES
        .iter()
        .map(|t| {
            conn.query_row(
                &format!("SELECT count(*) FROM {schema_name}.{t}"),
                [],
                |r| r.get(0),
            )
            .map(|n| (t.to_string(), n))
        })
        .collect()
}
