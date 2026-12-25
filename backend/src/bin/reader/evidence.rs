//! Attendance evidence. Only a confirmed submission is visible to an
//! organisation. Draft notes and invoice identifiers are protected separately.
use super::{Projection, commands::Commands};
use crate::commands::{path, setting, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

mod history {
    //! Delivery evidence history, with private notes withheld from observers.
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

    fn owns_or_manages() -> Expr {
        Expr::col(("r", "own")).or(Expr::col(("r", "manager")))
    }

    fn private_note(alias: &'static str, field: &'static str) -> Expr {
        Expr::case(owns_or_manages(), Expr::col((alias, field))).into()
    }

    pub(super) fn evidence_submissions() -> SelectStatement {
        Query::select()
            .columns([
                ("v", "id"),
                ("v", "session_id"),
                ("v", "revision"),
                ("v", "outcome"),
                ("v", "actual_start"),
                ("v", "actual_end"),
                ("v", "time_zone"),
                ("v", "scheduled_start"),
                ("v", "scheduled_end"),
                ("v", "created_at"),
            ])
            .expr_as(private_note("v", "notes"), "notes")
            .expr_as(private_note("v", "correction_reason"), "correction_reason")
            .from_as(("private", "delivery_submissions"), "v")
            .join_as(
                InnerJoin,
                ("private", "evidence_sessions"),
                "r",
                Expr::col(("r", "id")).equals(("v", "session_id")),
            )
            .and_where(
                owns_or_manages().or(Expr::col(("r", "latest_submission_id")).equals(("v", "id"))),
            )
            .take()
    }

    pub(super) fn evidence_events() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "session_id"),
                ("e", "submission_id"),
                ("e", "action"),
                ("e", "created_at"),
            ])
            .expr_as(private_note("e", "note"), "note")
            .from_as(("private", "delivery_events"), "e")
            .join_as(
                InnerJoin,
                ("private", "evidence_sessions"),
                "r",
                Expr::col(("r", "id")).equals(("e", "session_id")),
            )
            .and_where(
                owns_or_manages()
                    .or(Expr::col(("e", "action")).is_in(["confirmed", "customer_confirmed"])),
            )
            .take()
    }

    #[test]
    fn evidence_history_withholds_notes_and_correction_reason_by_case() {
        use sea_query::PostgresQueryBuilder;
        let submissions = evidence_submissions().to_string(PostgresQueryBuilder);
        let events = evidence_events().to_string(PostgresQueryBuilder);
        for (query, alias, field) in [
            (&submissions, "v", "notes"),
            (&submissions, "v", "correction_reason"),
            (&events, "e", "note"),
        ] {
            let guard =
                format!(r#"CASE WHEN ("r"."own" OR "r"."manager") THEN "{alias}"."{field}" END"#);
            assert!(query.contains(&guard), "{query}");
        }
        assert!(submissions.contains(r#""r"."latest_submission_id" = "v"."id""#));
        assert!(events.contains("'confirmed', 'customer_confirmed'"));
    }
}
mod invoices {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn evidence_invoice_items() -> SelectStatement {
        let sessions = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "evidence_sessions"), "r")
                .and_where(Expr::col(("r", "claim_id")).equals(("x", "claim_id")))
                .and_where(Expr::col(("a", "finance")).or(Expr::col(("r", "own"))))
                .take(),
        );
        Query::select()
            .columns([("x", "claim_id")])
            .expr_as(Expr::col(("x", "invoice_id")), "id")
            .column(("x", "interim"))
            .column(("i", "created_at"))
            .from_as(("public", "invoice_items"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("x", "invoice_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "evidence_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("x", "active")))
            .and_where(sessions)
            .take()
    }
}
mod scope {
    //! Typed attendance evidence actor and session projections.
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn role(role: &'static str) -> Expr {
        Expr::exists(
            one("private", "reader_roles", "r")
                .and_where(Expr::col(("r", "role")).eq(role))
                .take(),
        )
    }

    pub(super) fn evidence_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("a", "finance")])
            .expr_as(Expr::col(("a", "personal")), "teacher")
            .expr_as(role("client"), "client")
            .expr_as(
                Expr::col(("a", "finance")).or(grant("courses.manage")),
                "manager",
            )
            .from_as(("private", "analytics_actor"), "a")
            .take()
    }

    pub(super) fn evidence_sessions() -> SelectStatement {
        let own = Expr::col(("c", "lecturer_id")).equals(("a", "id"));
        let draft: Expr = Expr::case(own.clone(), Expr::col(("d", "draft"))).into();
        Query::select()
            .column(("s", "id"))
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .columns([
                ("c", "job_id"),
                ("j", "course_run_id"),
                ("j", "title"),
                ("p", "display_name"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("j", "time_zone"),
                ("d", "status"),
                ("d", "version"),
                ("d", "latest_submission_id"),
            ])
            .expr_as(own, "own")
            .columns([("a", "manager"), ("a", "teacher")])
            .expr_as(Expr::col(("m", "organisation_id")).is_not_null(), "member")
            .expr_as(Expr::col(("c", "status")), "claim_status")
            .column(("s", "released_at"))
            .expr_as(draft, "draft")
            .column(("c", "lecturer_id"))
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "delivery_records"),
                "d",
                Expr::col(("d", "session_id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "evidence_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "run",
                Expr::col(("run", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("run", "organisation_id")),
            )
            .and_where(
                Expr::col(("c", "lecturer_id"))
                    .equals(("a", "id"))
                    .or(Expr::col(("a", "manager")))
                    .or(Expr::col(("m", "organisation_id"))
                        .is_not_null()
                        .and(Expr::col(("d", "status")).eq("confirmed"))),
            )
            .take()
    }

    #[test]
    fn evidence_sessions_keep_own_manager_and_confirmed_member_paths() {
        use sea_query::PostgresQueryBuilder;
        let actor = evidence_actor().to_string(PostgresQueryBuilder);
        let sessions = evidence_sessions().to_string(PostgresQueryBuilder);
        assert!(actor.contains("analytics_actor") && actor.contains("courses.manage"));
        assert!(actor.contains("finance") && actor.contains("client"));
        for field in [
            "latest_submission_id",
            "own",
            "manager",
            "teacher",
            "member",
            "claim_status",
            "draft",
            "released_at",
        ] {
            assert!(sessions.contains(field), "missing session fact {field}");
        }
        assert!(sessions.contains("delivery_records") && sessions.contains("confirmed"));
        assert!(sessions.contains("dashboard_memberships"));
        assert!(sessions.contains(r#""c"."id" AS "claim_id""#));
    }
}
mod write {
    use super::{session, session_pin};
    use crate::commands::{Commands, member, path, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let scoped = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "evidence_sessions"), "r")
            .and_where(session_pin(Expr::col(("r", "id"))))
            .take();
        let permission = path()
            .is_in([
                "/rpc/save_delivery_draft",
                "/rpc/submit_delivery",
                "/rpc/review_delivery",
                "/rpc/confirm_customer_delivery",
            ])
            .and(Expr::exists(scoped));
        let claim_scope = Query::select()
            .column("claim_id")
            .from_as(("private", "evidence_sessions"), "r")
            .and_where(session_pin(Expr::col(("r", "id"))))
            .take();
        let reviewers = Query::select()
            .column("id")
            .from(("private", "evidence_reviewers"))
            .take();
        let lecturer = Query::select()
            .column("lecturer_id")
            .from_as(("private", "evidence_sessions"), "r")
            .and_where(session_pin(Expr::col(("r", "id"))))
            .take();
        let record_in_session = session_pin(Expr::col("session_id"));
        let operations_for_session = Expr::col("actor_id").eq(uid()).and(
            Expr::col("payload")
                .binary(PgBinOper::CastJsonField, "session_id")
                .eq(session()),
        );
        let notifications = member("resource_id", "evidence_write_event", "id")
            .and(Expr::col("kind").is_in([
                "delivery_confirmed",
                "delivery_disputed",
                "delivery_customer_confirmed",
                "delivery_correction_requested",
                "delivery_submitted",
            ]))
            .and(
                Expr::col("user_id")
                    .in_subquery(reviewers)
                    .or(Expr::col("user_id").in_subquery(lecturer)),
            );
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").is_in([
                "delivery.submit",
                "delivery.confirm",
                "delivery.customer_confirm",
                "delivery.dispute",
                "delivery.request_correction",
            ]))
            .and(session_pin(Expr::col("resource_id")));
        let definitions = [
            (
                "actor",
                "id,active",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "claim",
                "id",
                "public.job_claims",
                Expr::col("id").in_subquery(claim_scope),
                "select,update(id)",
            ),
            (
                "slot",
                "id",
                "public.assignment_sessions",
                session_pin(Expr::col("id")),
                "select,update(id)",
            ),
            (
                "record",
                "session_id,status,version,draft,latest_submission_id,updated_at",
                "private.delivery_records",
                record_in_session,
                "select,update(status,version,draft,latest_submission_id,updated_at)",
            ),
            (
                "ops",
                "actor_id,request_id,payload,result",
                "private.delivery_operations",
                operations_for_session,
                "select,insert",
            ),
            (
                "sub",
                "id,session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end",
                "private.delivery_submissions",
                session_pin(Expr::col("session_id")).and(Expr::col("lecturer_id").eq(uid())),
                "select,insert(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)",
            ),
            (
                "event",
                "id,session_id,submission_id,actor_id,action,note",
                "private.delivery_events",
                session_pin(Expr::col("session_id")).and(Expr::col("actor_id").eq(uid())),
                "select,insert(session_id,submission_id,actor_id,action,note)",
            ),
            (
                "notify",
                "user_id,kind,resource_id",
                "public.notifications",
                notifications,
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ];
        c.install_built("evidence_write_", permission, &definitions)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn evidence_writes_keep_session_pin_and_recipient_scope() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for path in [
                "/rpc/save_delivery_draft",
                "/rpc/submit_delivery",
                "/rpc/review_delivery",
                "/rpc/confirm_customer_delivery",
            ] {
                assert!(sql.contains(path));
            }
            assert!(sql.contains("evidence_sessions"));
            assert!(sql.contains("delivery_operations"));
            assert!(sql.contains("luminovia.evidence_id"));
            assert!(sql.contains(r#""payload" ->> 'session_id'"#));
            assert!(sql.contains("evidence_reviewers"));
            assert!(sql.contains("delivery.request_correction"));
            assert!(sql.contains("insert(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("evidence_actor", scope::evidence_actor()),
    built_view!("evidence_sessions", scope::evidence_sessions()),
    built_view!("evidence_invoice_items", invoices::evidence_invoice_items()),
    built_view!("evidence_submissions", history::evidence_submissions()),
    built_view!("evidence_events", history::evidence_events()),
    built_view!("evidence_reviewers", reviewers()),
];

fn session() -> Expr {
    setting("luminovia.evidence_id")
}

fn session_pin(column: Expr) -> Expr {
    column.cast_as("text").eq(session())
}

fn reviewers() -> SelectStatement {
    let own_session = Query::select()
        .expr(1)
        .from_as(("private", "evidence_sessions"), "r")
        .and_where(Expr::col(("r", "own")))
        .and_where(Expr::col(("r", "teacher")))
        .and_where(session_pin(Expr::col(("r", "id"))))
        .take();
    Query::select()
        .distinct()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "rp",
            Expr::col(("rp", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).ne(uid()))
        .and_where(Expr::col(("rp", "permission")).is_in(["courses.manage", "finance.manage"]))
        .and_where(path().eq("/rpc/submit_delivery"))
        .and_where(Expr::exists(own_session))
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn reviewer_scope_requires_own_teacher_session_and_the_submit_route() {
    let sql = reviewers().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "DISTINCT",
        r#""p"."id" <> (SELECT auth.uid())"#,
        "/rpc/submit_delivery",
        "luminovia.evidence_id",
        r#""r"."own""#,
        r#""r"."teacher""#,
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
