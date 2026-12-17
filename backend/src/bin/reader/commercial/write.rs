use crate::commands::{Commands, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let contract = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "commercial_contracts"), "c")
        .and_where(Expr::col(("c", "id")).equals(("contract_acceptances", "contract_id")))
        .and_where(Expr::col(("c", "user_id")).eq(uid()))
        .and_where(Expr::col(("c", "document_version_id")).is_not_null())
        .and_where(
            Expr::col(("c", "document_sha256")).equals(("contract_acceptances", "document_sha256")),
        )
        .take();
    let status_change = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "commercial_status"), "s")
        .and_where(Expr::col(("s", "id")).equals(("audit_events", "resource_id")))
        .take();
    let acknowledged = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "commercial_receipts"), "r")
        .and_where(Expr::col(("r", "contract_id")).equals(("audit_events", "resource_id")))
        .take();
    let activity = Expr::col("actor_id").eq(uid()).and(
        Expr::col("action")
            .eq("contract.status_changed")
            .and(Expr::exists(status_change))
            .or(Expr::col("action")
                .eq("contract.receipt_acknowledged")
                .and(Expr::exists(acknowledged))),
    );
    access.install_built(
        "commercial_",
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "commercial_scope"))
                .take(),
        ),
        &[
            (
                "status",
                "id,user_id,status,expires_at,revoked_at",
                "public.contracts",
                scalar_field("commercial_scope", "manage"),
                "select,update(status,revoked_at)",
            ),
            (
                "receipts",
                "id,user_id,contract_id,client_id,document_sha256",
                "public.contract_acceptances",
                Expr::col("user_id").eq(uid()).and(Expr::exists(contract)),
                "select,insert(user_id,contract_id,client_id,document_sha256)",
            ),
            (
                "activity",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                activity,
                "insert",
            ),
        ],
    )
}
