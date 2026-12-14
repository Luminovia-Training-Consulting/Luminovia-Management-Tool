//! Topic selection, taxonomy and template ownership. Every command uses its
//! existing permission view. A failed check aborts the caller's transaction.
use super::ReadError;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};

#[path = "../taxonomy_sql.rs"]
pub(super) mod sql;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn arm(db: &mut PgConnection, statement: &'static str) -> Result<&'static str> {
    sqlx::query("select set_config('luminovia.taxonomy_statement',$1,true)")
        .bind(format!("{:x}", Sha256::digest(statement.as_bytes())))
        .execute(db)
        .await?;
    Ok(statement)
}

// Validate only new references. Unchanged links can retain an archived topic.
// Lock in UUID order against archival, including for a copy from another row.
pub(super) async fn topics(
    db: &mut PgConnection,
    values: &[impl AsRef<str>],
    statement: &'static str,
) -> Result<&'static str> {
    if values.len() > 50000 {
        return Err(ReadError::TooLarge);
    }
    let ids: BTreeSet<&str> = values.iter().map(AsRef::as_ref).collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let active: Vec<bool> = sqlx::query_scalar(sql::TOPIC_LOCK)
        .bind(&ids)
        .fetch_all(&mut *db)
        .await?;
    if active.len() != ids.len() || active.contains(&false) {
        return Err(ReadError::BadRequest);
    }
    sqlx::query("select set_config('luminovia.selected_topics',$1,true)")
        .bind(ids.join(","))
        .execute(&mut *db)
        .await?;
    arm(db, statement).await
}

// Read back only rows written by this transaction, including savepoints.
// FOR SHARE prevents the checked template's ownership changing before commit.
pub(super) async fn owners(db: &mut PgConnection, runs: &[&str]) -> Result<()> {
    if !runs.is_empty() {
        let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(sql::OWNER_LOCK)
            .bind(runs)
            .fetch_all(&mut *db)
            .await?;
        if rows.len() != runs.len() {
            return Err(ReadError::Conflict);
        }
        if rows
            .into_iter()
            .any(|(company, owner)| owner.is_some() && owner != company)
        {
            return Err(ReadError::BadRequest);
        }
    }
    sqlx::query("select set_config('luminovia.taxonomy_statement','',true)")
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn publication(db: &mut PgConnection, run: &str, opening: bool) -> Result<()> {
    if opening {
        owners(db, &[run]).await
    } else {
        owners(db, &[]).await
    }
}

pub(super) fn hierarchy<'a>(
    tree: &BTreeMap<&'a str, (Option<&'a str>, bool)>,
    key: Option<&str>,
    parent: Option<&str>,
    archive: bool,
) -> Result<()> {
    if archive && key.is_some() && tree.values().any(|&(p, active)| active && p == key) {
        return Err(ReadError::BadRequest);
    }
    let mut chain = BTreeSet::new();
    let mut next = parent;
    while let Some(id) = next {
        if Some(id) == key || !chain.insert(id) {
            return Err(ReadError::BadRequest);
        }
        let &(ancestor, active) = tree.get(id).ok_or(ReadError::BadRequest)?;
        if !archive && Some(id) == parent && !active {
            return Err(ReadError::BadRequest);
        }
        next = ancestor;
    }
    Ok(())
}
