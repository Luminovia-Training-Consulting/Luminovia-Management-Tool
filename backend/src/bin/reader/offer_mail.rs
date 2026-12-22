//! Only a publication authenticated by the current command can publish an
//! offer. Install after the publication boundary and the native recipient
//! policy. Do not expose addresses, learner profiles or subscription data.
use super::commands::Commands;
use std::io::{self, Write};

mod delivery {
    //! Recipient delivery and outbox gates after a course offer publication.
    use super::source::{publication, source};
    use crate::commands::{Commands, Definition, member, setting, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::InnerJoin,
        Query,
        extension::postgres::{PgBinOper, PgFunc},
    };
    use std::io::{self, Write};

    pub(super) fn install(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let gate = source()
            .and(publication())
            .and(setting("luminovia.filter_origin").eq("published"))
            .and(setting("luminovia.filter_kind").eq("course_offer_published"))
            .and(setting_uuid("luminovia.filter_resource").eq(super::job()))
            .and(setting("luminovia.filter_stage").eq("insert"));

        let target_job = super::job();
        let notice_transaction = Func::cust("pg_catalog.transaction_timestamp");
        let notice_scope = || {
            Expr::col(("n", "kind"))
                .eq("course_offer_published")
                .and(Expr::col(("n", "resource_id")).eq(target_job.clone()))
                .and(Expr::col(("n", "created_at")).eq(notice_transaction.clone()))
                .and(member("user_id", "np_selected", "user_id"))
        };
        let selected_ids = Expr::from(
            Func::cust("pg_catalog.string_to_array")
                .arg(
                    Func::cust("NULLIF")
                        .arg(setting("luminovia.offer_mail_ids"))
                        .arg(""),
                )
                .arg(","),
        )
        .cast_as("uuid[]");
        let notices = notice_scope();
        let fresh = notice_scope()
            .and(Expr::col(("n", "id")).eq(PgFunc::any(selected_ids)))
            .and(crate::commands::current_change("n"));

        let delivery_rows = Query::select()
            .expr(1)
            .from_as(("private", "offer_mail_fresh"), "n")
            .join_as(
                InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("n", "user_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "notification_preferences"),
                "p",
                Expr::col(("p", "user_id"))
                    .equals(("u", "id"))
                    .and(Expr::col(("p", "job_updates"))),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("u", "id"))
                    .and(Expr::col(("a", "active"))),
            )
            .and_where(Expr::col(("n", "user_id")).equals(("d", "user_id")))
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .and_where(
                Expr::from(Func::cust("pg_catalog.length").arg(Expr::col(("u", "email")))).lte(254),
            )
            .and_where(Expr::col(("u", "email")).binary(
                PgBinOper::Regex,
                r"^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\.[^[:space:]<>@,;]+$",
            ))
            .and_where(crate::reader_scope::lecturer(("u", "id")))
            .take();

        let outbox_rows = Query::select()
            .expr(1)
            .from_as(("private", "offer_mail_fresh"), "n")
            .join_as(
                InnerJoin,
                ("private", "offer_mail_delivery"),
                "d",
                Expr::col(("d", "user_id")).equals(("n", "user_id")),
            )
            .and_where(Expr::col(("o", "notification_id")).equals(("n", "id")))
            .and_where(Expr::col(("o", "occurrence_at")).equals(("n", "created_at")))
            .and_where(Expr::col(("d", "email_enabled")).or(Expr::col(("d", "version")).eq(1)))
            .take();

        let definitions: [Definition<Expr>; 4] = [
            (
                "notices",
                "id,user_id,resource_id,kind,created_at",
                "public.notifications n",
                notices,
                "select(id),insert(user_id,kind,resource_id)",
            ),
            (
                "fresh",
                "id,user_id,created_at",
                "public.notifications n",
                fresh,
                "select",
            ),
            (
                "delivery",
                "user_id,email_enabled,version",
                "private.delivery_preferences d",
                Expr::exists(delivery_rows),
                "select",
            ),
            (
                "outbox",
                "notification_id,occurrence_at",
                "private.notification_email_outbox o",
                Expr::exists(outbox_rows),
                "insert(notification_id,occurrence_at)",
            ),
        ];
        c.install_built("offer_mail_", gate, &definitions)
    }
}
mod source {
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
}
fn job() -> sea_query::Expr {
    super::commands::setting_uuid("luminovia.published_job")
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut c = Commands::new(out, Some(login));
    source::install(&mut c)?;
    delivery::install(&mut c)
}

#[test]
fn offer_mail_retains_recipient_scope_and_insert_columns() {
    let mut output = Vec::new();
    install(&mut output, "offer_mail_test").unwrap();
    let sql = String::from_utf8(output).unwrap();
    for gate in [
        "course_offer_mail_publications",
        "pg_locks",
        "ExclusiveLock",
        "luminovia.filter_resource",
        "luminovia.offer_mail_ids",
        "np_selected",
        "email_confirmed_at",
    ] {
        assert!(sql.contains(gate), "missing offer-mail gate {gate}");
    }
    assert_eq!(sql.matches("from public.notifications n").count(), 2);
    assert!(sql.contains(r#""n"."resource_id" = "#));
    assert!(sql.contains("pg_catalog.string_to_array"));
    assert!(sql.contains("insert(user_id,kind,resource_id) on private.offer_mail_notices"));
    assert!(sql.contains("insert(notification_id,occurrence_at) on private.offer_mail_outbox"));
    assert!(
        sql.contains("select user_id,email_enabled,version from private.delivery_preferences d")
    );
}
