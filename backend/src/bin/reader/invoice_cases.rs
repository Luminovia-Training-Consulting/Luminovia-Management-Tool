//! Invoice review cases. Read only the actor's claims or cases within the
//! finance role. Keep submitted evidence separate from corrected schedules.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

mod claims {
    //! Typed actor and claim projections for invoice review cases.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn case_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("a", "lecturer"), ("a", "finance")])
            .from_as(("private", "commercial_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_installation"),
                "i",
                Expr::col(("i", "edition")).eq("internal"),
            )
            .and_where(Expr::col(("a", "lecturer")).or(Expr::col(("a", "finance"))))
            .take()
    }

    pub(super) fn case_claims() -> SelectStatement {
        let invoiced = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "invoice_items"), "it")
                .and_where(Expr::col(("it", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("it", "active")))
                .take(),
        );
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("j", "title"),
                ("c", "lecturer_id"),
                ("p", "display_name"),
                ("c", "status"),
                ("c", "created_at"),
                ("c", "total_amount"),
                ("c", "currency"),
            ])
            .expr_as(
                Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()),
                "mine",
            )
            .column(("j", "company_internal"))
            .expr_as(invoiced, "invoiced")
            .from_as(("public", "job_claims"), "c")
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
                JoinType::CrossJoin,
                ("private", "case_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "finance")).or(Expr::col(("a", "lecturer"))
                    .and(Expr::col(("a", "id")).equals(("c", "lecturer_id")))),
            )
            .take()
    }

    #[test]
    fn case_claims_preserve_actor_access_and_invoiced_fact() {
        use sea_query::PostgresQueryBuilder;
        let actor = case_actor().to_string(PostgresQueryBuilder);
        let claims = case_claims().to_string(PostgresQueryBuilder);
        assert!(actor.contains("commercial_scope") && actor.contains("reader_installation"));
        assert!(actor.contains("lecturer") && actor.contains("finance"));
        for field in [
            "total_amount",
            "currency",
            "mine",
            "company_internal",
            "invoiced",
            "invoice_items",
        ] {
            assert!(claims.contains(field), "missing claim fact {field}");
        }
        assert!(claims.contains("auth.uid"));
        assert!(claims.contains("case_actor"));
    }
}
mod requests {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn case_requests() -> SelectStatement {
        let active_item = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "invoice_items"), "i")
            .and_where(Expr::col(("i", "claim_id")).equals(("b", "claim_id")))
            .and_where(Expr::col(("i", "active")))
            .take();
        let outstanding = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "invoice_exception_approvals"), "b")
            .and_where(Expr::col(("b", "request_id")).equals(("r", "id")))
            .and_where(Expr::col(("b", "revoked_at")).is_null())
            .and_where(Expr::exists(active_item).not())
            .take();
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "claim_id"),
                ("r", "reason"),
                ("r", "status"),
                ("r", "requested_at"),
                ("r", "resolution_note"),
            ])
            .expr_as(Expr::col(("r", "requested_by")).eq(uid()), "mine")
            .expr_as(Expr::exists(outstanding), "outstanding")
            .from_as(("private", "invoice_review_requests"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "case_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "finance")).or(Expr::col(("a", "lecturer"))
                    .and(Expr::col(("r", "requested_by")).equals(("a", "id")))),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn case_requests_keep_caller_scope_and_outstanding_exception_gate() {
            let sql = case_requests().to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#""r"."requested_by" = (SELECT auth.uid()) AS "mine""#));
            for marker in [
                r#""a"."finance""#,
                r#""a"."lecturer""#,
                r#""r"."requested_by" = "a"."id""#,
                r#""b"."request_id" = "r"."id""#,
                r#""b"."revoked_at" IS NULL"#,
                r#""i"."claim_id" = "b"."claim_id""#,
                r#""i"."active""#,
            ] {
                assert!(sql.contains(marker), "{sql}");
            }
        }
    }
}
mod schedule {
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn case_sessions() -> SelectStatement {
        let superseded = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "assignment_session_supersessions"), "x")
                .and_where(Expr::col(("x", "session_id")).equals(("s", "id")))
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .columns([
                ("s", "id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "released_at"),
            ])
            .expr_as(superseded, "superseded")
            .from_as(("private", "case_claims"), "c")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "id")),
            )
            .take()
    }

    pub(super) fn case_schedule() -> SelectStatement {
        let claim = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "case_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("s", "job_id")))
                .take(),
        );
        Query::select()
            .columns([("s", "id"), ("s", "job_id")])
            .from_as(("public", "job_sessions"), "s")
            .and_where(claim)
            .take()
    }
}
mod write {
    //! Narrow mutation views for invoice review requests and their audit events.
    use crate::commands::{Commands, Definition, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};
    use std::io::{self, Write};

    fn linked_case(view: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", view), "r")
            .and_where(Expr::col(("r", "id")).equals(("audit_events", "resource_id")))
            .take()
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let user = uid();
        let mine = Query::select()
            .expr(1)
            .from_as(("private", "case_claims"), "c")
            .and_where(Expr::col(("c", "id")).equals(("invoice_review_requests", "claim_id")))
            .and_where(Expr::col(("c", "mine")))
            .take();
        let submit = Expr::col(("invoice_review_requests", "requested_by"))
            .eq(user.clone())
            .and(scalar_field("case_actor", "lecturer"))
            .and(Expr::exists(mine));
        let resolve = scalar_field("case_actor", "finance");
        let requested = linked_case("case_submit");
        let resolved = linked_case("case_resolve")
            .and_where(Expr::col(("r", "resolved_by")).eq(user.clone()))
            .take();
        let audit = Expr::col(("audit_events", "actor_id")).eq(user).and(
            Expr::col(("audit_events", "action"))
                .eq("invoice.review_requested")
                .and(Expr::exists(requested))
                .or(Expr::col(("audit_events", "action"))
                    .eq("invoice.review_resolved")
                    .and(Expr::exists(resolved))),
        );
        let definitions: [Definition<Expr>; 3] = [
            (
                "submit",
                "id,claim_id,requested_by,request_id,reason,status",
                "private.invoice_review_requests",
                submit,
                "select,insert(claim_id,requested_by,request_id,reason)",
            ),
            (
                "resolve",
                "id,claim_id,reason,status,resolved_by,resolved_at,resolution_note",
                "private.invoice_review_requests",
                resolve,
                "select,update(status,resolved_by,resolved_at,resolution_note)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ];
        let case_actor = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "case_actor"))
                .take(),
        );
        c.install_built("case_", case_actor, &definitions)
    }

    #[test]
    fn invoice_case_write_views_keep_correlated_actor_and_audit_guards() {
        let mut output = Vec::new();
        let mut commands = Commands::new(&mut output, Some("reader_fixture"));
        super::commands(&mut commands).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("insert(claim_id,requested_by,request_id,reason)"));
        assert!(sql.contains("update(status,resolved_by,resolved_at,resolution_note)"));
        assert!(sql.contains("case_claims"));
        assert!(sql.contains("invoice.review_requested"));
        assert!(sql.contains("invoice.review_resolved"));
        assert!(sql.contains(r#""r"."resolved_by" = (SELECT auth.uid())"#));
        assert!(sql.contains(r#""c"."id" = "invoice_review_requests"."claim_id""#));
        assert!(sql.contains(r#""r"."id" = "audit_events"."resource_id""#));
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("case_actor", claims::case_actor()),
    built_view!("case_claims", claims::case_claims()),
    built_view!("case_sessions", schedule::case_sessions()),
    built_view!("case_schedule", schedule::case_schedule()),
    built_view!("case_requests", requests::case_requests()),
];

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(access)
}

#[test]
fn invoice_cases_keep_distinct_submission_resolution_and_audit_grants() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(out).unwrap();
    for grant in [
        "grant select,insert(claim_id,requested_by,request_id,reason) on private.case_submit",
        "grant select,update(status,resolved_by,resolved_at,resolution_note) on private.case_resolve",
        "grant insert on private.case_audit",
    ] {
        assert!(sql.contains(grant), "{sql}");
    }
}
