use crate::commands::{Commands, member, path, scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait, Query};
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "register_write_",
        path().eq("/rpc/create_accounting_export").and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "analytics_actor"))
                .take(),
        )),
        &[
            (
                "account",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "lecturer",
                "id",
                "public.invoices",
                member("id", "register_lecturer", "id"),
                "select,update(id)",
            ),
            (
                "customer",
                "id",
                "private.accounting_customer_invoices",
                member("id", "register_customer", "id"),
                "select,update(id)",
            ),
            (
                "snapshots",
                "id,actor_id,source,requires_gross,invoice_ids,records,sha256",
                "private.accounting_exports",
                Expr::col("actor_id").eq(uid()).and(
                    Expr::col("source")
                        .eq(setting("luminovia.register_source"))
                        .and(
                            Expr::col("requires_gross")
                                .not()
                                .or(scalar_field("analytics_actor", "gross")),
                        ),
                ),
                "select(id),insert(actor_id,source,requires_gross,invoice_ids,records,sha256)",
            ),
            (
                "operations",
                "actor_id,request_id,payload,result",
                "private.accounting_operations",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid()).and(
                    Expr::col("action")
                        .eq("accounting.export_created")
                        .and(member("resource_id", "register_snapshots", "id")),
                ),
                "insert",
            ),
        ],
    )
}
