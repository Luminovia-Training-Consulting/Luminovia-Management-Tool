//! Resolve an entire course against one version, never a mixture of contracts.
use super::{ReadError, period::stamp};
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

/// Rows must be ordered by descending version for a single teacher.
pub(super) fn coverage(rows: &[PgRow], first: i64, last: i64) -> Result<Option<String>, ReadError> {
    let mut parents = BTreeMap::new();
    let mut chosen = None;
    for row in rows {
        let key: &str = row.try_get("id")?;
        if chosen.is_none() && stamp(row.try_get("effective_from")?)?.as_microsecond() <= first {
            let end = row
                .try_get::<Option<&str>, _>("expires_at")?
                .map(stamp)
                .transpose()?;
            if row.try_get::<&str, _>("status")? != "active"
                || end.is_some_and(|t| t.as_microsecond() < last)
            {
                return Ok(None);
            }
            chosen = Some(key);
        }
        parents.insert(
            key,
            (
                row.try_get::<Option<&str>, _>("parent_contract_id")?,
                row.try_get::<bool, _>("revoked")?,
            ),
        );
    }
    let mut current = chosen;
    let mut visited = BTreeSet::new();
    while let Some(key) = current {
        if !visited.insert(key) {
            return Ok(None);
        }
        let Some((parent, false)) = parents.get(key) else {
            return Ok(None);
        };
        current = *parent;
    }
    Ok(chosen.map(str::to_owned))
}
