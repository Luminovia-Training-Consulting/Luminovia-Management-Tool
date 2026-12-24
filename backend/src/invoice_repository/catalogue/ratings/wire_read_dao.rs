use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use sqlx::{Error, PgConnection};

fn assignment(class: &str, job: &str) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("course_id"))
        .expr(text("organisation_id"))
        .from(("private", "class_claims"))
        .and_where(Expr::col("job_id").eq(uuid(job)))
        .and_where(Expr::col("class_id").eq(uuid(class)));
    q
}

fn ends(claim: &str) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("ends_at"))
        .from(("private", "class_slots"))
        .and_where(Expr::col("claim_id").eq(uuid(claim)));
    q
}

pub(super) fn scope(class: &str) -> SelectStatement {
    let mut q = Query::select();
    q.column("id")
        .from(("private", "class_scope"))
        .and_where(Expr::col("id").eq(uuid(class)))
        .and_where(Expr::col("company"));
    q
}

fn comments_by_ids(ids: &[&str]) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("comment")
        .from(("private", "class_ratings"))
        .and_where(uuid_set("id", ids))
        .and_where(Expr::col("mine"));
    q
}

pub(super) async fn load(
    db: &mut PgConnection,
    class: &str,
    job: &str,
) -> Result<Option<super::Assignment>, Error> {
    let (sql, args) = statement(&assignment(class, job));
    Ok(sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|(claim, course, org)| super::Assignment { claim, course, org }))
}
pub(super) async fn last_slot(
    db: &mut PgConnection,
    claim: &str,
) -> super::Result<Option<jiff::Timestamp>> {
    let (sql, args) = statement(&ends(claim));
    crate::invoice_repository::period::final_end(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn own_comments(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<std::collections::HashMap<String, String>, Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let (sql, args) = statement(&comments_by_ids(ids));
    let rows: Vec<(String, String)> = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    Ok(rows.into_iter().collect())
}

pub(super) enum VoteLock {
    Job,
    Course,
    Company,
}

pub(super) fn vote_lock(kind: VoteLock, id: &str) -> SelectStatement {
    let (table, mode) = match kind {
        VoteLock::Job => ("class_vote_job", LockType::Share),
        VoteLock::Course => ("class_vote_course", LockType::Update),
        VoteLock::Company => ("class_vote_company", LockType::Share),
    };
    let mut q = Query::select();
    q.column("id")
        .from(("private", table))
        .and_where(Expr::col("id").eq(uuid(id)))
        .lock(mode);
    q
}

pub(super) async fn exists(db: &mut PgConnection, q: SelectStatement) -> Result<bool, Error> {
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vote_lock_modes_and_bound_keys() {
        for (kind, suffix) in [
            (VoteLock::Job, "FOR SHARE"),
            (VoteLock::Course, "FOR UPDATE"),
            (VoteLock::Company, "FOR SHARE"),
        ] {
            let (sql, _) = statement(&vote_lock(kind, "untrusted-key"));
            assert!(sql.0.as_str().ends_with(suffix));
            assert!(sql.0.as_str().contains("$1"));
            assert!(!sql.0.as_str().contains("untrusted-key"));
        }
    }
}
