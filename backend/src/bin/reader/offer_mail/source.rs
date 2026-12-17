use crate::commands::{Commands, member, setting};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn source() -> Expr {
    let publication = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "notification_published_jobs"), "b")
        .and_where(Expr::col(("b", "job_id")).eq(super::job()))
        .take();
    Expr::custom_keyword("CURRENT_USER")
        .eq("authenticated")
        .and(setting("request.method").eq("POST"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_installation"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        ))
        .and(Expr::exists(publication))
}

pub(super) fn publication() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_offer_mail_publications"), "b")
            .and_where(Expr::col(("b", "job_id")).eq(super::job()))
            .and_where(Expr::col(("b", "portal_notice")))
            .and_where(crate::commands::current_change("b"))
            .take(),
    )
}

pub(super) fn install(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let published_run = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "id")).equals(("j", "course_run_id")))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .take(),
    );
    c.install_built(
        "offer_mail_",
        source(),
        &[
            (
                "job",
                "id,course_run_id,claim_deadline,urgent_reopened_at",
                "public.jobs j",
                Expr::col(("j", "id"))
                    .eq(super::job())
                    .and(Expr::col(("j", "status")).eq("published"))
                    .and(published_run),
                "select",
            ),
            (
                "slots",
                "id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                member("job_id", "offer_mail_job", "id"),
                "select",
            ),
            (
                "plan",
                "id,starts_at,ends_at",
                "public.course_sessions",
                member("course_run_id", "offer_mail_job", "course_run_id"),
                "select",
            ),
            (
                "publication",
                "job_id,portal_notice",
                "private.course_offer_mail_publications",
                Expr::col("portal_notice").and(member("job_id", "offer_mail_job", "id")),
                "insert(job_id,portal_notice)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn offer_mail_source_is_authenticated_and_transaction_pinned() {
        let source_query = Query::select().expr(source()).take();
        let sql = source_query.to_string(PostgresQueryBuilder);
        assert!(sql.contains("CURRENT_USER = 'authenticated'"));
        assert!(sql.contains("request.method"));
        assert!(sql.contains("notification_published_jobs"));
        let publication_query = Query::select().expr(publication()).take();
        let sql = publication_query.to_string(PostgresQueryBuilder);
        assert!(sql.contains("course_offer_mail_publications"));
        assert!(sql.contains("pg_current_xact_id()"));
        assert!(sql.contains("ExclusiveLock"));
    }
}
