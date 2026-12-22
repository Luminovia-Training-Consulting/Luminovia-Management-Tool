//! Scope each marketplace operation to the signed-in actor, original
//! assignment and offer. Prices and schedule decisions live in Rust.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

mod assignments {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn swap_assignments_v2() -> SelectStatement {
        let open_offer = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "replacement_offers"), "o")
                .and_where(Expr::col(("o", "original_claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("o", "status")).eq("open"))
                .take(),
        );
        Query::select()
            .columns([("c", "id"), ("c", "job_id"), ("c", "title"), ("c", "own")])
            .column(("p", "display_name"))
            .from_as(("private", "release_claims_v2"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("c", "invoiced")).not())
            .and_where(Expr::col(("c", "emergency")).not())
            .and_where(open_offer.not())
            .take()
    }

    pub(super) fn swap_job_times() -> SelectStatement {
        let assign = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "swap_assignments_v2"), "a")
                .and_where(Expr::col(("a", "job_id")).equals(("s", "job_id")))
                .take(),
        );
        Query::select()
            .columns([("s", "job_id"), ("s", "starts_at")])
            .from_as(("public", "job_sessions"), "s")
            .and_where(assign)
            .take()
    }

    #[test]
    fn assignments_exclude_open_offers_for_the_same_claim() {
        let sql = swap_assignments_v2().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#""o"."original_claim_id" = "c"."id""#));
        assert!(sql.contains(r#""o"."status" = 'open'"#));
        assert!(sql.contains(r#"NOT "c"."invoiced""#));
        assert!(sql.contains(r#"NOT "c"."emergency""#));
    }
}
mod board {
    //! Typed marketplace board and proposed replacement time projections.
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn swap_board() -> SelectStatement {
        Query::select()
            .column(("n", Asterisk))
            .columns([("o", "created_at")])
            .expr_as(Expr::col(("o", "emergency")), "urgent")
            .columns([("o", "version"), ("o", "mode"), ("o", "reason")])
            .expr_as(
                Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()),
                "own",
            )
            .expr_as(Expr::col(("j", "id")), "job_id")
            .columns([
                ("j", "time_zone"),
                ("j", "terms"),
                ("j", "terms_version"),
                ("j", "rate_unit"),
                ("j", "delivery_type"),
                ("j", "amount"),
                ("j", "total_amount"),
                ("j", "currency"),
                ("f", "pricing_mode"),
                ("f", "gross_amount"),
                ("f", "gross_total_amount"),
                ("f", "platform_percent_override"),
                ("f", "platform_share_fixed_total"),
                ("f", "platform_share_per_teaching_day"),
                ("f", "regular_percent"),
                ("f", "senior_percent"),
                ("f", "training_components"),
                ("j", "capacity"),
            ])
            .from_as(("private", "notice_replacements"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("private", "replacement_offers"),
                "o",
                Expr::col(("o", "id")).equals(("n", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("o", "original_claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "f",
                Expr::col(("f", "job_id")).equals(("j", "id")),
            )
            .and_where(
                crate::commands::path()
                    .is_in(["/rpc/replacement_marketplace", "/rpc/claim_replacement"]),
            )
            .take()
    }

    pub(super) fn swap_times() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("a", "id")), "offer_id")
            .columns([("t", "id"), ("t", "starts_at"), ("t", "ends_at")])
            .expr_as(
                Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
                "mode",
            )
            .column(("d", "overrides_enabled"))
            .expr_as(
                Expr::col(("ov", "config")).binary(PgBinOper::CastJsonField, "mode"),
                "override_mode",
            )
            .from_as(("private", "swap_board"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_sessions"),
                "t",
                Expr::col(("t", "job_id")).equals(("a", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("t", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_session_delivery"),
                "ov",
                Expr::col(("ov", "course_session_id")).equals(("t", "course_session_id")),
            )
            .take()
    }

    #[test]
    fn replacement_board_keeps_notice_columns_and_path_scope() {
        use sea_query::PostgresQueryBuilder;
        let board = swap_board().to_string(PostgresQueryBuilder);
        let times = swap_times().to_string(PostgresQueryBuilder);
        assert!(board.contains("\"n\".*"));
        assert!(board.contains("replacement_offers") && board.contains("job_commission_offers"));
        assert!(board.contains("replacement_marketplace") && board.contains("claim_replacement"));
        for field in [
            "platform_percent_override",
            "training_components",
            "urgent",
            "own",
        ] {
            assert!(board.contains(field), "missing board field {field}");
        }
        assert!(times.contains("training_course_delivery"));
        assert!(times.contains("training_session_delivery"));
        assert!(times.contains("override_mode") && times.contains("defaults"));
    }
}
mod parties {
    //! Actor and proposer facts for a replacement offer.
    use crate::commands::path;
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin},
        Query, SelectStatement,
        extension::postgres::PgFunc,
    };

    pub(super) fn swap_parties() -> SelectStatement {
        let proposer_can_manage = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "profiles"), "p")
                .join_as(
                    InnerJoin,
                    ("public", "user_roles"),
                    "u",
                    Expr::col(("u", "user_id")).equals(("p", "id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "role_permissions"),
                    "rp",
                    Expr::col(("rp", "role")).equals(("u", "role")),
                )
                .and_where(Expr::col(("p", "id")).equals(("o", "requested_by")))
                .and_where(Expr::col(("p", "active")))
                .and_where(Expr::col(("rp", "permission")).eq("jobs.manage"))
                .take(),
        );
        let invitation_route = Expr::col(("o", "mode"))
            .eq("open")
            .or(Expr::col(("a", "id")).eq(PgFunc::any(Expr::col(("o", "invited_user_ids")))));
        Query::select()
            .columns([
                ("o", "id"),
                ("c", "job_id"),
                ("o", "original_claim_id"),
                ("o", "requested_by"),
                ("c", "lecturer_id"),
            ])
            .expr_as(
                Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
                "can_manage",
            )
            .expr_as(proposer_can_manage, "proposer_can_manage")
            .from_as(("private", "replacement_offers"), "o")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("o", "original_claim_id")),
            )
            .join_as(CrossJoin, ("private", "market_actor"), "a", Expr::val(true))
            .and_where(
                Expr::col(("a", "manager"))
                    .or(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                    .or(Expr::col(("a", "teacher"))
                        .and(invitation_route)
                        .and(path().eq("/rpc/claim_replacement"))),
            )
            .take()
    }

    #[test]
    fn swap_parties_keep_claim_and_invitation_path_boundaries() {
        use sea_query::PostgresQueryBuilder;
        let sql = swap_parties().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""a"."id" = ANY("o"."invited_user_ids")"#));
        assert!(sql.contains("/rpc/claim_replacement"));
        assert!(sql.contains("jobs.manage"));
        assert!(sql.contains("proposer_can_manage"));
        assert!(sql.contains("active"));
        assert!(sql.contains("replacement_offers"));
        assert!(sql.contains("lecturer_id"));
    }
}
mod write {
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("swap_assignments_v2", assignments::swap_assignments_v2()),
    built_view!("swap_job_times", assignments::swap_job_times()),
    built_view!("swap_board", board::swap_board()),
    built_view!("swap_times", board::swap_times()),
    built_view!("swap_parties", parties::swap_parties()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn replacement_write_grants_keep_insert_and_update_separate() {
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    for marker in [
        "grant select,update(status,version,replacement_claim_id,completed_at) on private.swap_write_offers",
        "grant insert,select(id) on private.swap_write_new",
        "grant select,insert(user_id,kind,resource_id) on private.swap_write_notices",
        "grant insert on private.swap_write_events",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
