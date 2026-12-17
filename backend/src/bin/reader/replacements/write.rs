use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let permission = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .take(),
    )
    .and(path().is_in([
        "/rpc/request_replacement",
        "/rpc/claim_replacement",
        "/rpc/cancel_replacement",
    ]));
    let parties = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "swap_parties"), "s")
        .and_where(Expr::col(("s", "id")).equals(("notifications", "resource_id")))
        .and_where(
            Expr::col(("notifications", "kind"))
                .eq("replacement_available")
                .and(Expr::col(("s", "can_manage")))
                .or(Expr::col(("notifications", "kind"))
                    .eq("replacement_completed")
                    .and(Expr::col(("s", "lecturer_id")).equals(("notifications", "user_id")))),
        )
        .take();
    let definitions = [
        (
            "people",
            "id,active",
            "public.profiles",
            Expr::col("id").eq(uid()),
            "select,update(id)",
        ),
        (
            "receipts",
            "actor_id,request_id,payload,result",
            "private.replacement_requests",
            Expr::col("actor_id").eq(uid()),
            "select,insert",
        ),
        (
            "own",
            "id,status",
            "public.job_claims",
            Expr::col("lecturer_id").eq(uid()),
            "select",
        ),
        (
            "offers",
            "id,original_claim_id,status,version,replacement_claim_id,completed_at",
            "private.replacement_offers",
            member("id", "swap_parties", "id"),
            "select,update(status,version,replacement_claim_id,completed_at)",
        ),
        (
            "new",
            "id,original_claim_id,requested_by,reason,mode,invited_user_ids,emergency,job_version",
            "private.replacement_offers",
            Expr::col("requested_by")
                .eq(uid())
                .and(Expr::col("original_claim_id").eq(scalar_field("release_target", "id")))
                .and(path().eq("/rpc/request_replacement")),
            "insert,select(id)",
        ),
        (
            "notices",
            "user_id,kind,resource_id,id,created_at",
            "public.notifications",
            Expr::exists(parties),
            "select,insert(user_id,kind,resource_id)",
        ),
        (
            "events",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").is_in([
                    "replacement.opened",
                    "replacement.cancelled",
                    "replacement.completed",
                ]))
                .and(member("resource_id", "swap_parties", "id")),
            "insert",
        ),
    ];
    c.install_built("swap_write_", permission, &definitions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_writes_keep_exact_routes_and_party_gates() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, None);
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for path in [
            "/rpc/request_replacement",
            "/rpc/claim_replacement",
            "/rpc/cancel_replacement",
        ] {
            assert!(sql.contains(path));
        }
        assert!(sql.contains("release_target"));
        assert!(sql.contains("replacement_available"));
        assert!(sql.contains("replacement_completed"));
        assert!(sql.contains(r#""s"."id" = "notifications"."resource_id""#));
        assert!(sql.contains(r#""s"."lecturer_id" = "notifications"."user_id""#));
    }
}
