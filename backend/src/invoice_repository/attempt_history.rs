//! A new attempt supersedes an earlier release even before it has a review.
//! Keep grading and pathway scopes separate. Filter released evidence only
//! after selecting the current attempt and its latest non-draft review.
use super::{MAX_PAYMENTS, ReadError};
use sqlx::{PgConnection, postgres::PgRow};
use std::collections::BTreeMap;

mod dao;
pub(super) use dao::signatures;
pub(super) enum Scope<'a> {
    Grade(&'a [String]),
    Path(Option<&'a str>),
}

type Attempt = (i32, String, Option<i32>);

fn retain_latest(current: &mut BTreeMap<String, Attempt>, assignment: String, next: Attempt) {
    use std::collections::btree_map::Entry;
    match current.entry(assignment) {
        Entry::Vacant(slot) => {
            slot.insert(next);
        }
        Entry::Occupied(mut slot) if next > *slot.get() => {
            slot.insert(next);
        }
        Entry::Occupied(_) => {}
    }
}

pub(super) async fn load(db: &mut PgConnection, scope: Scope<'_>) -> Result<Vec<PgRow>, ReadError> {
    if matches!(scope, Scope::Grade([])) {
        return Ok(Vec::new());
    }
    let require_all = matches!(scope, Scope::Grade(_));
    let mut current = BTreeMap::new();
    {
        let mut rows = dao::records(db, scope);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (assignment, number, attempt, version) = row?;
            retain_latest(&mut current, assignment, (number, attempt, version));
            if current.len() > MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
        }
    }
    // A pending path attempt hides older releases. Only discard it after
    // reduction. Grading still needs the row even without a review.
    let count = current.len();
    let (attempts, versions): (Vec<_>, Vec<_>) = current
        .into_values()
        .filter(|(_, _, version)| require_all || version.is_some())
        .map(|(_, attempt, version)| (attempt, version))
        .unzip();
    if attempts.is_empty() {
        return Ok(Vec::new());
    }
    let rows = dao::details(db, require_all, attempts, versions).await?;
    if rows.len() > count || (require_all && rows.len() != count) {
        return Err(ReadError::Invalid);
    }
    Ok(rows)
}

#[test]
fn pending_attempt_supersedes_released_reviews_regardless_of_fetch_order() {
    let rows = [
        ("one", 1, "old", Some(7)),
        ("one", 2, "new", None),
        ("two", 1, "other", None),
        ("two", 1, "other", Some(2)),
        ("two", 1, "other", Some(1)),
    ];
    let mut reversed = rows;
    reversed.reverse();
    for records in [rows, reversed] {
        let mut current = BTreeMap::new();
        for (key, number, attempt, review) in records {
            retain_latest(
                &mut current,
                key.to_owned(),
                (number, attempt.to_owned(), review),
            );
        }
        assert_eq!(current["one"], (2, "new".into(), None));
        assert_eq!(current["two"], (1, "other".into(), Some(2)));
    }
}

#[cfg(test)]
#[path = "attempt_history/dao_test.rs"]
mod dao_test;
