//! A new attempt supersedes an earlier release even before it has a review.
//! Keep grading and pathway scopes separate. Filter released evidence only
//! after selecting the current attempt and its latest non-draft review.
use super::{MAX_PAYMENTS, ReadError};
use sqlx::{PgConnection, postgres::PgRow};
use std::collections::BTreeMap;

pub(super) enum Scope<'a> {
    Grade(&'a [String]),
    Path(Option<&'a str>),
}
pub(super) const GRADE_KEYS: &str = "select id::text,attempt_no,attempt_id::text,version from private.grading_attempt_history where id=any($1::text[]::uuid[])";
pub(super) const PATH_KEYS: &str =
    "select id::text,attempt_no,attempt_id::text,version from private.paths_attempt_history
 where ($1::text is null and published_version is not null) or id=$1::text::uuid";
pub(super) const GRADES:&str="select id::text,attempt_id::text,assignment_version::int,team_rubric::text,rubric::text,version::int,state::text,scores::text
 from private.grading_attempt_history a join unnest($1::text[]::uuid[],$2::integer[]) picked(attempt,rev)
 on a.attempt_id=picked.attempt and a.version is not distinct from picked.rev limit 50001";
pub(super) const PATHS:&str="select id::text,title,attempt_id::text,version::int,scores::text,team_rubric::text,rubric::text
 from private.paths_attempt_history a join unnest($1::text[]::uuid[],$2::integer[]) picked(attempt,rev)
 on a.attempt_id=picked.attempt and a.version=picked.rev
 where state='released' order by title,a.id limit 50001";

pub(super) async fn load(db: &mut PgConnection, scope: Scope<'_>) -> Result<Vec<PgRow>, ReadError> {
    type Record = (String, i32, String, Option<i32>);
    let require_all = matches!(scope, Scope::Grade(_));
    let (keys, statement) = match scope {
        Scope::Grade(ids) => (sqlx::query_as::<_, Record>(GRADE_KEYS).bind(ids), GRADES),
        Scope::Path(id) => (sqlx::query_as::<_, Record>(PATH_KEYS).bind(id), PATHS),
    };
    let mut current = BTreeMap::new();
    {
        let mut rows = keys.fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (assignment, number, attempt, version) = row?;
            let next = (number, attempt, version);
            let head = current.entry(assignment).or_insert_with(|| next.clone());
            if next > *head {
                *head = next
            }
            if current.len() > MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
        }
    }
    if current.is_empty() {
        return Ok(vec![]);
    }
    let (attempts, versions): (Vec<_>, Vec<_>) =
        current.into_values().map(|(_, a, v)| (a, v)).unzip();
    let rows = sqlx::query(statement)
        .bind(&attempts)
        .bind(versions)
        .fetch_all(db)
        .await?;
    if rows.len() > attempts.len() || (require_all && rows.len() != attempts.len()) {
        return Err(ReadError::Invalid);
    }
    Ok(rows)
}
