use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use sqlx::{Error, PgConnection};

pub(super) fn assignment(class: &str, job: &str) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("course_id"))
        .expr(text("organisation_id"))
        .from(("private", "class_claims"))
        .and_where(Expr::col("job_id").eq(uuid(job)))
        .and_where(Expr::col("class_id").eq(uuid(class)));
    q
}

pub(super) fn ends(claim: &str) -> SelectStatement {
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

pub(super) fn comment(id: &str) -> SelectStatement {
    let mut q = Query::select();
    q.column("comment")
        .from(("private", "class_ratings"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("mine"));
    q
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
