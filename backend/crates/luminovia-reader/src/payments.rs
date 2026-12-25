//! Invoice commands. Owners can edit labels, never payment or review fields.
use super::commands::{Commands, member, path, scalar_field, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

const REVIEW: &str = "/rpc/review_invoice";
const RECORD: &str = "/rpc/record_invoice_payment";
const VOID: &str = "/rpc/void_invoice_payment";

fn finance() -> Expr {
    scalar_field("analytics_actor", "finance")
}

fn label_audit() -> Expr {
    Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").eq("invoice.labels_changed"))
        .and(member("resource_id", "billing_labels", "id"))
}

fn payment_audit() -> Expr {
    let review = Expr::col("action").eq("invoice.reviewed").and(member(
        "resource_id",
        "billing_invoices",
        "id",
    ));
    let payment = Expr::col("action")
        .is_in(["invoice.payment_recorded", "invoice.payment_voided"])
        .and(member("resource_id", "billing_payments", "id"));
    Expr::col("actor_id").eq(uid()).and(review.or(payment))
}

fn active_credit() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "invoice_items"), "x")
            .and_where(Expr::col(("x", "active")))
            .and_where(
                Expr::col(("x", "invoice_id")).equals(("invoice_series_credits", "invoice_id")),
            )
            .take(),
    )
}

fn notice() -> Expr {
    let recipient = Query::select()
        .expr(1)
        .from_as(("private", "billing_invoices"), "i")
        .and_where(Expr::col(("i", "user_id")).equals(("notifications", "user_id")))
        .and_where(Expr::col(("i", "id")).equals(("notifications", "resource_id")))
        .take();
    Expr::col("kind")
        .is_in([
            "invoice_approved",
            "invoice_rejected",
            "invoice_cancelled",
            "invoice_paid",
            "invoice_fully_credited",
            "payment_received",
        ])
        .and(Expr::exists(recipient))
}

fn void_target() -> Expr {
    path()
        .eq(VOID)
        .and(Expr::col("id").eq(setting_uuid("luminovia.void_payment")))
        .and(
            Expr::col("voided_by")
                .is_null()
                .or(Expr::col("voided_by").eq(uid())),
        )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let actor = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "analytics_actor"))
            .take(),
    );
    c.install_built(
        "billing_",
        path().eq("/rpc/set_invoice_labels").and(actor),
        &[
            (
                "labels",
                "id,labels",
                "public.invoices",
                Expr::col("user_id").eq(uid()).or(finance()),
                "select,update(labels)",
            ),
            (
                "label_audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                label_audit(),
                "insert",
            ),
        ],
    )?;
    let finance_route = path().is_in([REVIEW, RECORD, VOID]).and(finance());
    let targets = [
        (
            "invoices",
            "id,user_id,status,total_amount,currency,series_approval_id,note,reviewed_by,reviewed_at",
            "public.invoices",
            Expr::val(true),
            "select,update(status,note,reviewed_by,reviewed_at)",
        ),
        (
            "lines",
            "invoice_id,active,claim_id",
            "public.invoice_items",
            path().eq(REVIEW),
            "select,update(active)",
        ),
        (
            "payments",
            "id,invoice_id,amount,currency,paid_at,reference,recorded_by,client_id,voided_at,voided_by,void_reason",
            "public.payment_records",
            Expr::val(true),
            "select",
        ),
        (
            "new",
            "id,invoice_id,amount,currency,paid_at,reference,recorded_by,client_id",
            "public.payment_records",
            path().eq(RECORD).and(Expr::col("recorded_by").eq(uid())),
            "select(id),insert(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id)",
        ),
        (
            "void",
            "id,voided_at,voided_by,void_reason",
            "public.payment_records",
            void_target(),
            "select,update(voided_at,voided_by,void_reason)",
        ),
        (
            "corrections",
            "credited_payment_ids",
            "private.invoice_series_corrections",
            Expr::col("withdrawn_at").is_null(),
            "select",
        ),
        (
            "credits",
            "payment_id",
            "private.invoice_series_credits",
            active_credit(),
            "select",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            payment_audit(),
            "insert",
        ),
        (
            "notices",
            "user_id,kind,resource_id,created_at,read_at,id",
            "public.notifications",
            notice(),
            "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
        ),
    ];
    c.install_built("billing_", finance_route, &targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn installed(login: Option<&str>) -> String {
        let mut out = Vec::new();
        commands(&mut Commands::new(&mut out, login)).unwrap();
        String::from_utf8(out).unwrap()
    }
    #[test]
    fn label_permissions_cannot_change_invoice_status() {
        let sql = installed(Some("test_writer"));
        assert!(
            sql.contains("grant select,update(labels) on private.billing_labels to authenticated;")
        );
        assert!(sql.contains("grant select,update(voided_at,voided_by,void_reason) on private.billing_void to authenticated;"));
        assert!(!installed(None).contains("grant "));
    }
    #[test]
    fn payment_void_requires_a_pinned_payment_and_actor() {
        let sql = sea_query::Query::select()
            .expr(void_target())
            .to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(VOID));
        assert!(
            sql.contains("NULLIF(pg_catalog.current_setting('luminovia.void_payment', TRUE), '')")
        );
        assert!(sql.contains(r#""voided_by" IS NULL OR "voided_by" = (SELECT auth.uid())"#));
    }
}
