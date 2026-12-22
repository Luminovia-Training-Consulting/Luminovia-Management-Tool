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
mod dao_test {
    use super::{Scope, load};
    use crate::invoice_repository::dao_fixture;
    use crate::invoice_repository::dao_fixture::Kind;
    use sqlx::Row;

    #[tokio::test]
    #[ignore = "requires isolated PostgreSQL DAO fixture"]
    async fn pending_path_attempt_hides_earlier_released_attempt() {
        let mut tx = dao_fixture::begin().await;
        dao_fixture::table(
            &mut tx,
            "paths_attempt_history",
            &[
                ("id", Kind::Uuid),
                ("attempt_no", Kind::Integer),
                ("attempt_id", Kind::Uuid),
                ("version", Kind::Integer),
                ("published_version", Kind::Integer),
                ("title", Kind::Text),
                ("scores", Kind::Text),
                ("team_rubric", Kind::Text),
                ("rubric", Kind::Text),
                ("state", Kind::Text),
            ],
        )
        .await;

        dao_fixture::row(
            &mut tx,
            "paths_attempt_history",
            &[
                ("id", "00000000-0000-4000-8000-000000000001"),
                ("published_version", "3"),
                ("attempt_no", "1"),
                ("attempt_id", "00000000-0000-4000-8000-000000000011"),
                ("version", "7"),
                ("title", "Earlier release"),
                ("scores", "{}"),
                ("state", "released"),
            ],
        )
        .await;
        let scope = || Scope::Path(Some("00000000-0000-4000-8000-000000000001"));
        let released = load(&mut tx, scope()).await.unwrap();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].get::<i32, _>("version"), 7);

        dao_fixture::row(
            &mut tx,
            "paths_attempt_history",
            &[
                ("id", "00000000-0000-4000-8000-000000000001"),
                ("published_version", "3"),
                ("attempt_no", "2"),
                ("attempt_id", "00000000-0000-4000-8000-000000000012"),
                ("title", "Current pending attempt"),
                ("state", "submitted"),
            ],
        )
        .await;

        let rows = load(&mut tx, scope())
            .await
            .expect("DAO query should succeed");
        assert!(rows.is_empty(), "older release leaked past pending attempt");
        let other = "00000000-0000-4000-8000-000000000002";
        dao_fixture::row(
            &mut tx,
            "paths_attempt_history",
            &[
                ("id", other),
                ("attempt_no", "1"),
                ("published_version", "2"),
                ("attempt_id", "00000000-0000-4000-8000-000000000013"),
                ("version", "6"),
                ("state", "released"),
                ("title", "Other"),
            ],
        )
        .await;
        let mixed = load(&mut tx, Scope::Path(None)).await.unwrap();
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].get::<&str, _>("id"), other);
    }

    #[tokio::test]
    #[ignore = "requires isolated PostgreSQL DAO fixture"]
    async fn grading_keeps_unreviewed_work() {
        let mut tx = dao_fixture::begin().await;
        assert!(load(&mut tx, Scope::Grade(&[])).await.unwrap().is_empty());
        dao_fixture::table(
            &mut tx,
            "grading_attempt_history",
            &[
                ("id", Kind::Uuid),
                ("attempt_no", Kind::Integer),
                ("attempt_id", Kind::Uuid),
                ("assignment_version", Kind::Integer),
                ("team_rubric", Kind::Json),
                ("rubric", Kind::Json),
                ("version", Kind::Integer),
                ("state", Kind::Text),
                ("scores", Kind::Json),
            ],
        )
        .await;
        let id = "00000000-0000-4000-8000-000000000003";
        dao_fixture::row(
            &mut tx,
            "grading_attempt_history",
            &[
                ("id", id),
                ("attempt_no", "1"),
                ("attempt_id", "00000000-0000-4000-8000-000000000014"),
                ("assignment_version", "1"),
                ("state", "submitted"),
            ],
        )
        .await;
        let rows = load(&mut tx, Scope::Grade(&[id.to_owned()])).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get::<Option<i32>, _>("version"), None);
        assert_eq!(rows[0].get::<&str, _>("state"), "submitted");
    }
}
