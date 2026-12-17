use crate::commands::uid;
use crate::reader_scope::grant;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn notice_removal_keys() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("e", "resource_id")), "claim_id")
        .columns([("e", "id"), ("e", "created_at")])
        .from_as(("public", "audit_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "resource_id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(Expr::col(("c", "status")).eq("cancelled"))
        .and_where(Expr::col(("e", "action")).eq("claim.cancelled"))
        .and_where(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(
                        Expr::col(("e", "details")).binary(PgBinOper::CastJsonField, "reason"),
                    ))
                    .arg(""),
            )
            .is_not_null(),
        )
        .take()
}

pub(super) fn notice_removal_details() -> SelectStatement {
    let newer = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "notice_removal_keys"), "newer")
        .and_where(Expr::col(("newer", "claim_id")).equals(("k", "claim_id")))
        .and_where(
            Expr::tuple([
                Expr::col(("newer", "created_at")),
                Expr::col(("newer", "id")),
            ])
            .gt(Expr::tuple([
                Expr::col(("k", "created_at")),
                Expr::col(("k", "id")),
            ])),
        )
        .take();
    Query::select()
        .columns([("k", "claim_id"), ("k", "id")])
        .expr_as(
            Expr::col(("e", "details")).binary(PgBinOper::CastJsonField, "reason"),
            "reason",
        )
        .expr_as(Expr::col(("e", "actor_id")).ne(uid()), "appealable")
        .from_as(("private", "notice_removal_keys"), "k")
        .join_as(
            JoinType::InnerJoin,
            ("public", "audit_events"),
            "e",
            Expr::col(("e", "id")).equals(("k", "id")),
        )
        .and_where(Expr::exists(newer).not())
        .take()
}

pub(super) fn notice_appeals() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "claim_id")), "id")
        .column(("j", "title"))
        .from_as(("private", "assignment_removal_appeals"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("a", "decision")).is_null())
        .and_where(grant("jobs.manage"))
        .take()
}

pub(super) fn notice_substitutions() -> SelectStatement {
    Query::select()
        .columns([("s", "id")])
        .expr_as(
            Expr::col(("s", "quote")).binary(PgBinOper::CastJsonField, "title"),
            "title",
        )
        .columns([("s", "expires_at"), ("s", "status")])
        .from_as(("private", "job_substitutions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "original_claim_id")),
        )
        .and_where(
            uid()
                .is_in([
                    Expr::col(("s", "target_user_id")),
                    Expr::col(("s", "proposed_by")),
                    Expr::col(("c", "lecturer_id")),
                ])
                .or(grant("jobs.manage")),
        )
        .take()
}

pub(super) fn notice_partial() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .expr_as(Expr::col(("j", "id")), "job_id")
        .column(("j", "title"))
        .from_as(("private", "partial_teaching_replacements"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "source_claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(
            Expr::col(("c", "lecturer_id"))
                .eq(uid())
                .or(grant("jobs.manage")),
        )
        .take()
}

pub(super) fn notice_withdrawals() -> SelectStatement {
    Query::select()
        .column(("w", "id"))
        .expr_as(Expr::col(("j", "id")), "job_id")
        .column(("j", "title"))
        .from_as(("private", "assignment_withdrawals"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("w", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notice_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(
            Expr::col(("w", "lecturer_id"))
                .eq(uid())
                .or(grant("jobs.manage")),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn assignment_notices_keep_latest_appeal_and_manager_scope() {
        let keys = notice_removal_keys().to_string(PostgresQueryBuilder);
        assert!(keys.contains("claim.cancelled"));
        assert!(keys.contains("btrim"));
        let details = notice_removal_details().to_string(PostgresQueryBuilder);
        assert!(details.contains(
            "(\"newer\".\"created_at\", \"newer\".\"id\") > (\"k\".\"created_at\", \"k\".\"id\")"
        ));
        assert!(
            notice_appeals()
                .to_string(PostgresQueryBuilder)
                .contains("jobs.manage")
        );
        assert!(
            notice_substitutions()
                .to_string(PostgresQueryBuilder)
                .contains("target_user_id")
        );
    }
}
