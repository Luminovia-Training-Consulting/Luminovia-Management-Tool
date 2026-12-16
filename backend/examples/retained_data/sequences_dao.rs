//! Sequences are not covered by pg_tables or MVCC. Both installations must
//! remain quiescent. Never call nextval to infer a sequence's next position.
use super::{Fingerprint, MAX_ITEMS, Result, Tables, digest};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

fn fingerprint(
    owner: &str,
    kind: &str,
    definition: [i64; 5],
    cycle: bool,
    visible: Option<i64>,
    (value, called): (i64, bool),
) -> Result<Fingerprint> {
    // pg_sequences.last_value is also NULL for inaccessible sequences.
    // Accept NULL only after an authoritative read confirms is_called=false.
    if visible != called.then_some(value) {
        return Err("unavailable or changing sequence position".into());
    }
    let [start, min, max, step, cache] = definition.map(i64::to_be_bytes);
    Ok(digest(&[
        Some(owner.as_bytes()),
        Some(kind.as_bytes()),
        Some(&start),
        Some(&min),
        Some(&max),
        Some(&step),
        Some(&cache),
        Some(&[u8::from(cycle)]),
        Some(&value.to_be_bytes()),
        Some(&[u8::from(called)]),
    ]))
}

pub(super) async fn scan(conn: &mut PgConnection) -> Result<Tables> {
    let (sql, args) = statement(
        Query::select()
            .columns(["schemaname", "sequencename", "sequenceowner"])
            .expr(Expr::col("data_type").cast_as("text"))
            .columns([
                "start_value",
                "min_value",
                "max_value",
                "increment_by",
                "cache_size",
                "cycle",
                "last_value",
            ])
            .from(("pg_catalog", "pg_sequences"))
            .limit(MAX_ITEMS as u64 + 1),
    );
    type Definition = (
        String,
        String,
        String,
        String,
        i64,
        i64,
        i64,
        i64,
        i64,
        bool,
        Option<i64>,
    );
    let rows = sqlx::query_as_with::<_, Definition, _>(sql, args)
        .fetch_all(&mut *conn)
        .await?;
    if rows.len() > MAX_ITEMS {
        return Err("too many sequences".into());
    }
    let mut sequences = Tables::new();
    for (schema, name, owner, kind, start, min, max, step, cache, cycle, visible) in rows {
        if schema.starts_with("pg_") || schema == "information_schema" {
            continue;
        }
        // Identifiers come only from the catalogue. Direct access requires
        // schema USAGE and sequence SELECT, not just nextval privileges.
        let (sql, args) = statement(
            Query::select()
                .columns(["last_value", "is_called"])
                .from((schema.clone(), name.clone())),
        );
        let position = sqlx::query_as_with(sql, args)
            .persistent(false)
            .fetch_one(&mut *conn)
            .await?;
        let hash = fingerprint(
            &owner,
            &kind,
            [start, min, max, step, cache],
            cycle,
            visible,
            position,
        )?;
        sequences.insert((schema, name), vec![hash]);
    }
    Ok(sequences)
}

#[test]
fn distinguishes_pending_and_consumed_values_and_rejects_hidden_positions() {
    let state = |step, visible, called| {
        fingerprint(
            "owner",
            "bigint",
            [1, 1, 100, step, 1],
            false,
            visible,
            (1, called),
        )
    };
    let pending = state(1, None, false).unwrap();
    let consumed = state(1, Some(1), true).unwrap();
    assert_ne!(pending, consumed);
    assert_ne!(pending, state(2, None, false).unwrap());
    assert!(state(1, None, true).is_err());
    assert!(state(1, Some(2), true).is_err());
    assert!(state(1, Some(1), false).is_err());
}
