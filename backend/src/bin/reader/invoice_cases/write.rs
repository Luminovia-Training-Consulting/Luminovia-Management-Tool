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
    assert!(sql.contains(r#""r"."resolved_by" = auth.uid()"#));
    assert!(sql.contains(r#""c"."id" = "invoice_review_requests"."claim_id""#));
    assert!(sql.contains(r#""r"."id" = "audit_events"."resource_id""#));
}
