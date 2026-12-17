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
