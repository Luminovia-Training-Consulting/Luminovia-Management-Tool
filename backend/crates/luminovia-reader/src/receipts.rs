//! Limited recipient data for invoice transitions. No contact details are
//! passed to the command service. Mail delivery uses the ordinary outbox.
use super::{
    Projection,
    commands::{Commands, scalar_field, uid},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
use std::io::{self, Write};

mod hooks {
    //! The offline installer may narrow a known pre-existing trigger. Unknown,
    //! disabled and missing triggers must not be changed.
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

    fn installed(table: &str, name: &str, expected: String) -> SelectStatement {
        let definition = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
        let original = Func::cust("pg_catalog.regexp_replace")
            .arg(definition)
            .arg(r" WHEN \(\(SESSION_USER <> '[a-z_][a-z0-9_]*'::name\)\)")
            .arg("");
        let known = Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(
                Expr::col(("t", "tgrelid"))
                    .eq(Expr::val(format!("private.{table}")).cast_as("regclass")),
            )
            .and_where(Expr::col(("t", "tgname")).eq(name.to_owned()))
            .and_where(Expr::col(("t", "tgisinternal")).not())
            .and_where(Expr::col(("t", "tgenabled")).eq("O"))
            .and_where(Expr::from(original).eq(expected))
            .take();
        Query::select()
            .expr_as(Expr::exists(known), "legacy_receipt")
            .take()
    }

    /// Existing Supabase callers still need the old hooks until their routes have
    /// moved. Restrict each known hook to those callers. Never create a legacy
    /// trigger on an installation that already removed it.
    pub(crate) fn separate_writers(
        out: &mut impl std::io::Write,
        login: &str,
    ) -> std::io::Result<()> {
        for (table, name, columns, handler) in [
            (
                "invoice_review_requests",
                "invoice_review_request_receipt",
                "status",
                "notify_invoice_review_request()",
            ),
            (
                "invoice_exception_approvals",
                "invoice_exception_decision_receipt",
                "revoked_at",
                "notify_invoice_exception_decision('invoice_exception')",
            ),
            (
                "invoice_series_approvals",
                "invoice_series_decision_receipt",
                "revoked_at",
                "notify_invoice_exception_decision('invoice_series')",
            ),
            (
                "invoice_series_corrections",
                "invoice_correction_inbox",
                "accepted, withdrawn_at",
                "notify_invoice_correction()",
            ),
            (
                "invoice_series_repayments",
                "invoice_correction_repayment_inbox",
                "voided_at",
                "notify_invoice_correction_repayment()",
            ),
        ] {
            let original = format!(
                "CREATE TRIGGER {name} AFTER INSERT OR UPDATE OF {columns} ON private.{table} FOR EACH ROW"
            );
            let action = format!("EXECUTE FUNCTION private.{handler}");
            let probe = installed(table, name, format!("{original} {action}"))
                .to_string(PostgresQueryBuilder);
            writeln!(
                out,
                r#"{probe} \gset
\if :legacy_receipt
create or replace trigger {name} after insert or update of {columns} on private.{table}
    for each row when (session_user <> '{login}'::name) execute function private.{handler};
\endif"#
            )?;
        }
        Ok(())
    }
}
pub(super) use hooks::separate_writers;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("receipt_managers", managers()),
    built_view!("receipt_teachers", teachers()),
];

fn actor() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "case_actor"))
            .take(),
    )
}
fn managers() -> SelectStatement {
    let authorized = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("r", "permission")).eq("finance.manage"))
        .take();
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(actor())
        .and_where(Expr::exists(authorized))
        .take()
}
fn teachers() -> SelectStatement {
    let eligible = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "lecturer_id")])
        .from_as(("private", "case_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::exists(eligible))
        .take()
}

fn kind() -> Expr {
    Expr::col(("notifications", "kind"))
}
fn resource(view: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", view), "r")
        .and_where(Expr::col(("r", "id")).equals(("notifications", "resource_id")))
        .take()
}
fn manager_notice() -> Expr {
    let recipient = Query::select()
        .expr(1)
        .from(("private", "receipt_managers"))
        .and_where(Expr::col("id").equals(("notifications", "user_id")))
        .take();
    let pending = resource("case_requests")
        .and_where(Expr::col(("r", "status")).eq("pending"))
        .take();
    let answered = resource("series_write_response")
        .and_where(Expr::col(("r", "accepted")).is_not_null())
        .take();
    let review = kind()
        .eq("invoice_review_requested")
        .and(Expr::exists(pending));
    let correction = kind()
        .is_in([
            "invoice_correction_acknowledged",
            "invoice_correction_disputed",
        ])
        .and(Expr::col(("notifications", "user_id")).ne(uid()))
        .and(Expr::exists(answered));
    Expr::exists(recipient).and(review.or(correction))
}

fn teacher_notice() -> Expr {
    let event = |kinds: [&'static str; 2], view: &'static str| {
        let related = resource(view)
            .and_where(Expr::col(("r", "claim_id")).equals(("t", "id")))
            .take();
        kind().is_in(kinds).and(Expr::exists(related))
    };
    let repayment = resource("series_repayments")
        .join_as(
            InnerJoin,
            ("private", "series_corrections"),
            "c",
            Expr::col(("c", "id")).equals(("r", "correction_id")),
        )
        .and_where(Expr::col(("c", "claim_id")).equals(("t", "id")))
        .take();
    let related = event(
        ["invoice_exception_available", "invoice_exception_revoked"],
        "series_exceptions",
    )
    .or(event(
        ["invoice_series_available", "invoice_series_revoked"],
        "series_approvals",
    ))
    .or(event(
        [
            "invoice_correction_proposed",
            "invoice_correction_withdrawn",
        ],
        "series_corrections",
    ))
    .or(kind()
        .is_in([
            "invoice_correction_repayment_recorded",
            "invoice_correction_repayment_voided",
        ])
        .and(Expr::exists(repayment)));
    let target = Query::select()
        .expr(1)
        .from_as(("private", "receipt_teachers"), "t")
        .and_where(Expr::col(("t", "lecturer_id")).equals(("notifications", "user_id")))
        .and_where(related)
        .take();
    scalar_field("case_actor", "finance").and(Expr::exists(target))
}
pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    access.install_built(
        "receipt_to_",
        actor(),
        &[
            (
                "manager",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                manager_notice(),
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            ),
            (
                "teacher",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                teacher_notice(),
                "select,insert(user_id,kind,resource_id)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn every_teacher_event_is_linked_to_the_recipients_claim() {
        let sql = Query::select()
            .expr(teacher_notice())
            .to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches(r#""claim_id" = "t"."id""#).count(), 4);
        assert!(sql.contains(r#""t"."lecturer_id" = "notifications"."user_id""#));
        assert!(sql.contains(r#""c"."id" = "r"."correction_id""#));
    }
    #[test]
    fn finance_recipients_need_an_active_account_and_permission() {
        let sql = managers().to_string(PostgresQueryBuilder);
        assert!(sql.contains("finance.manage"));
        assert!(sql.contains(r#""p"."active""#));
        assert!(!sql.contains("email"));
    }
}
