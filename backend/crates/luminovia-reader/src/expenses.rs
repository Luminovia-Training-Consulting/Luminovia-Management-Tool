//! The personal projection never exposes billing customers or reviewer identities.
use super::Projection;

mod projections {
    use crate::commands::{scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn expense_actor() -> SelectStatement {
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "time_zone"),
                ("a", "personal"),
                ("a", "finance"),
            ])
            .expr_as(
                Expr::col(("a", "finance")).and(setting("luminovia.expense_mode").eq("review")),
                "staff",
            )
            .from_as(("private", "analytics_actor"), "a")
            .and_where(Expr::col(("a", "personal")).or(Expr::col(("a", "finance"))))
            .take()
    }

    pub(super) fn expense_selection() -> SelectStatement {
        let optional = |table, field| {
            Expr::case(Expr::col(("a", "staff")), Expr::col((table, field)))
                .finally(Expr::val(Option::<String>::None))
        };
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "claim_id"),
                ("e", "lecturer_id"),
                ("e", "session_id"),
                ("e", "session_starts_at"),
                ("e", "state"),
                ("e", "revision"),
                ("e", "category"),
                ("e", "spent_on"),
                ("e", "description"),
                ("e", "currency"),
                ("e", "requested_amount"),
                ("e", "approved_amount"),
                ("e", "receipt_version_id"),
                ("e", "review_note"),
                ("e", "invoice_id"),
                ("e", "paid_on"),
                ("e", "payment_reference"),
                ("j", "title"),
                ("j", "course_run_id"),
                ("v", "original_name"),
                ("i", "number"),
            ])
            .expr_as(Expr::col(("i", "status")), "invoice_status")
            .expr_as(optional("p", "display_name"), "lecturer_name")
            .expr_as(optional("o", "id"), "customer_id")
            .expr_as(optional("o", "name"), "customer_name")
            .expr_as(
                Expr::case(
                    Expr::col(("a", "staff")).and(Expr::col(("o", "name")).is_null()),
                    Expr::col(("j", "customer_name")),
                )
                .finally(Expr::val(Option::<String>::None)),
                "job_customer_name",
            )
            .from_as(("private", "lecturer_expenses"), "e")
            .join_as(
                JoinType::CrossJoin,
                ("private", "expense_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("e", "receipt_version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "lecturer_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("e", "invoice_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("e", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).eq(Func::coalesce([
                    Expr::col(("l", "organisation_id")),
                    Expr::col(("r", "organisation_id")),
                ])),
            )
            .and_where(
                Expr::col(("a", "staff")).or(Expr::col(("a", "personal"))
                    .and(Expr::col(("e", "lecturer_id")).equals(("a", "id")))),
            )
            .take()
    }

    pub(super) fn expense_invoices() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("e", "id")), "expense_id")
            .columns([("i", "id"), ("i", "number"), ("i", "issued_on")])
            .from_as(("private", "lecturer_expenses"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoice_items"),
                "x",
                Expr::col(("x", "claim_id"))
                    .equals(("e", "claim_id"))
                    .and(Expr::col(("x", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id"))
                    .equals(("x", "invoice_id"))
                    .and(Expr::col(("i", "user_id")).equals(("e", "lecturer_id"))),
            )
            .and_where(Expr::col(("i", "currency")).equals(("e", "currency")))
            .and_where(Expr::col(("i", "status")).is_in(["approved", "paid"]))
            .and_where(Expr::col(("e", "lecturer_id")).ne(uid()))
            .and_where(scalar_field("expense_actor", "staff"))
            .take()
    }

    pub(super) fn expense_assignments() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("c", "created_at"), ("j", "title")])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(scalar_field("expense_actor", "personal"))
            .take()
    }

    pub(super) fn expense_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "claim_id")])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "expense_assignments"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .and_where(Expr::col(("s", "lecturer_id")).eq(uid()))
            .take()
    }

    #[test]
    fn expense_scope_keeps_staff_only_identity_and_blocks_self_review() {
        use sea_query::PostgresQueryBuilder;
        let selection = expense_selection().to_string(PostgresQueryBuilder);
        assert!(selection.contains(r#"CASE WHEN ("a"."staff") THEN "p"."display_name""#));
        assert!(selection.contains(r#"CASE WHEN ("a"."staff") THEN "o"."id""#));
        let invoices = expense_invoices().to_string(PostgresQueryBuilder);
        assert!(invoices.contains(r#""e"."lecturer_id" <> (SELECT auth.uid())"#));
        assert!(invoices.contains(r#"SELECT "staff" FROM "private"."expense_actor""#));
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("expense_actor", projections::expense_actor()),
    built_view!("expense_selection", projections::expense_selection()),
    built_view!("expense_invoices", projections::expense_invoices()),
    built_view!("expense_assignments", projections::expense_assignments()),
    built_view!("expense_slots", projections::expense_slots()),
];
mod write {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    // A clean scan alone isn't enough. Bind the reservation to the exact
    // version, digest and owner, including outstanding removal requests.
    fn eligible_receipt() -> Expr {
        let target = Expr::col(("op", "target_id"));
        let deleted = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                Expr::col(("op", "kind"))
                    .eq("document")
                    .and(target.clone().equals(("d", "id")))
                    .or(Expr::col(("op", "status")).ne("completed").and(
                        target.is_in(
                            [
                                "owner_id",
                                "uploaded_by",
                                "job_id",
                                "room_id",
                                "current_version_id",
                            ]
                            .map(|field| Expr::col(("d", field))),
                        ),
                    )),
            )
            .take();
        let fenced = Query::select()
            .expr(1)
            .from_as(("private", "deletion_storage_fences"), "f")
            .and_where(Expr::col(("f", "path")).equals(("v", "object_path")))
            .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
            .take();
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "document_versions"), "v")
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    ("public", "documents"),
                    "d",
                    Expr::col(("d", "id")).equals(("v", "document_id")),
                )
                .and_where(
                    Expr::col(("v", "id")).equals(("expense_receipt_reservations", "version_id")),
                )
                .and_where(Expr::col(("v", "status")).eq("clean"))
                .and_where(Expr::col(("v", "scanner_version")).is_not_null())
                .and_where(
                    Expr::col(("v", "sha256"))
                        .equals(("expense_receipt_reservations", "expected_sha256")),
                )
                .and_where(Expr::col(("d", "owner_id")).eq(uid()))
                .and_where(Expr::col(("d", "kind")).eq("expense_receipt"))
                .and_where(Expr::col(("d", "deleted_at")).is_null())
                .and_where(Expr::exists(deleted).not())
                .and_where(Expr::exists(fenced).not())
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let gate = path().eq("/rpc/lecturer_expense_action").and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "expense_actor"))
                .take(),
        ));
        let personal = scalar_field("expense_actor", "personal");
        let staff = scalar_field("expense_actor", "staff");
        let own = Expr::col("lecturer_id").eq(uid()).and(personal.clone());
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").is_in([
                "expense.submit",
                "expense.resubmit",
                "expense.correction",
                "expense.rejected",
                "expense.approve",
                "expense.link",
                "expense.reimburse",
            ]))
            .and(member(
                "resource_id",
                "expense_write_commands",
                "expense_id",
            ));
        c.install_built(
            "expense_write_",
            gate,
            &[
                (
                    "commands",
                    "actor_id,request_id,expense_id,revision,command,result",
                    "private.lecturer_expense_commands",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "own",
                    "id,claim_id,lecturer_id,session_id,session_starts_at,category,spent_on,\
                description,currency,requested_amount,receipt_version_id,state,\
                revision,review_note,updated_at",
                    "private.lecturer_expenses",
                    own.clone().and(staff.clone().not()),
                    "select,insert(claim_id,lecturer_id,session_id,session_starts_at,\
                category,spent_on,description,currency,requested_amount,receipt_version_id,\
                state,revision),update(session_id,session_starts_at,category,spent_on,\
                description,currency,requested_amount,receipt_version_id,state,\
                revision,review_note,updated_at)",
                ),
                (
                    "staff",
                    "id,lecturer_id,claim_id,currency,requested_amount,spent_on,revision,\
                state,approved_amount,review_note,invoice_id,paid_on,payment_reference,\
                updated_at",
                    "private.lecturer_expenses",
                    Expr::col("lecturer_id").ne(uid()).and(staff),
                    "select,update(state,revision,approved_amount,review_note,invoice_id,\
                paid_on,payment_reference,updated_at)",
                ),
                (
                    "claims",
                    "id,status",
                    "public.job_claims",
                    own.clone(),
                    "select,update(id)",
                ),
                (
                    "slots",
                    "id,claim_id,starts_at",
                    "public.assignment_sessions",
                    own,
                    "select,update(id)",
                ),
                (
                    "reservations",
                    "version_id,expense_id",
                    "private.expense_receipt_reservations",
                    Expr::col("owner_id")
                        .eq(uid())
                        .and(personal)
                        .and(eligible_receipt()),
                    "select,update(expense_id)",
                ),
                (
                    "invoices",
                    "id",
                    "public.invoices",
                    member("id", "expense_invoices", "id"),
                    "select,update(id)",
                ),
                (
                    "items",
                    "invoice_id,claim_id",
                    "public.invoice_items",
                    Expr::col("active").and(member("invoice_id", "expense_invoices", "id")),
                    "select,update(invoice_id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    audit,
                    "insert",
                ),
            ],
        )
    }
}
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Commands;

    #[test]
    fn expense_command_grants_require_actor_and_scanned_unblocked_receipts() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("expense_fixture"))).unwrap();
        let ddl = String::from_utf8(output).unwrap();
        assert_eq!(ddl.matches("/rpc/lecturer_expense_action").count(), 10);
        let receipt = ddl
            .split_once("create or replace view private.expense_write_reservations ")
            .unwrap()
            .1
            .split_once("create or replace view")
            .unwrap()
            .0;
        for check in [
            "owner_id",
            "expected_sha256",
            "scanner_version",
            "'clean'",
            "deletion_operations",
            "deletion_storage_fences",
            "'portal-clean'",
            "'portal-quarantine'",
            "select,update(expense_id)",
        ] {
            assert!(receipt.contains(check), "{check}");
        }
        assert!(ddl.contains("grant select,update(state,revision,approved_amount,review_note,invoice_id,paid_on,payment_reference,updated_at) on private.expense_write_staff"));
        assert!(ddl.contains("grant insert on private.expense_write_audit"));
    }
}
