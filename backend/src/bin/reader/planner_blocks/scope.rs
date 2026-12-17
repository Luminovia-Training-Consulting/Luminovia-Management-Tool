use crate::commands::{scalar_field, setting_uuid};
use crate::reader_scope::grant;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn manager() -> Expr {
    scalar_field("block_actor", "manager")
}
pub(super) fn block_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "teacher")])
        .expr_as(
            Expr::col(("a", "manager")).and(grant("courses.manage")),
            "manager",
        )
        .expr_as(setting_uuid("luminovia.block_id"), "target")
        .from_as(("private", "market_actor"), "a")
        .take()
}
pub(super) fn block_companies() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(manager())
        .take()
}
pub(super) fn block_originals() -> SelectStatement {
    Query::select()
        .columns([
            ("b", "job_id"),
            ("b", "course_run_id"),
            ("b", "organisation_id"),
            ("b", "source_key"),
            ("b", "external_id"),
            ("b", "module_key"),
            ("b", "source_version"),
            ("b", "source"),
            ("b", "reviewed"),
            ("b", "provisional"),
        ])
        .from_as(("private", "training_block_imports"), "b")
        .and_where(manager())
        .take()
}
pub(super) fn block_schedule() -> SelectStatement {
    Query::select()
        .columns(["organisation_id", "source_key", "external_id", "source"])
        .from(("private", "training_block_internal_schedule"))
        .and_where(manager())
        .take()
}
pub(super) fn block_offers() -> SelectStatement {
    Query::select()
        .columns([("b", "job_id")])
        .expr_as(
            Expr::col(("b", "reviewed")).binary(PgBinOper::CastJsonField, "code"),
            "code",
        )
        .expr_as(
            Expr::col(("b", "source")).binary(PgBinOper::CastJsonField, "department"),
            "department",
        )
        .columns([("j", "status"), ("b", "provisional")])
        .from_as(("private", "training_block_imports"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("b", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_visible_jobs"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "block_actor"))
                .take(),
        ))
        .take()
}
pub(super) fn block_jobs() -> SelectStatement {
    let visible = Query::select()
        .column("id")
        .from(("private", "reader_visible_jobs"))
        .take();
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    Query::select()
        .columns([
            ("b", "job_id"),
            ("b", "version"),
            ("j", "status"),
            ("j", "title"),
        ])
        .expr_as(
            Expr::col(("b", "reviewed")).binary(PgBinOper::CastJsonField, "code"),
            "code",
        )
        .expr_as(
            Expr::col(("b", "source")).binary(PgBinOper::CastJsonField, "department"),
            "department",
        )
        .columns([
            ("j", "description"),
            ("j", "terms"),
            ("b", "provisional"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("j", "rate_unit"),
        ])
        .column(("r", "response"))
        .columns([("j", "delivery_type"), ("j", "location")])
        .from_as(("private", "training_block_imports"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("b", "job_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "block_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_block_responses"),
            "r",
            Expr::col(("r", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("r", "lecturer_id")).equals(("a", "id"))),
        )
        .and_where(
            Expr::col(("a", "manager"))
                .eq(true)
                .or(Expr::col(("a", "teacher"))
                    .eq(true)
                    .and(Expr::col(("j", "id")).in_subquery(visible))
                    .and(
                        Expr::col(("j", "status"))
                            .is_in(["published", "filled"])
                            .or(Expr::exists(confirmed)),
                    )),
        )
        .take()
}
