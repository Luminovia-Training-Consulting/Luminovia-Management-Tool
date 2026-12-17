use crate::{commands::uid, reader_scope::operational};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn delivery_slots() -> SelectStatement {
    let customer = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_customer_jobs"), "cj")
            .and_where(Expr::col(("cj", "id")).equals(("j", "id")))
            .take(),
    );
    let assigned = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "assignment_sessions"), "a")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("a", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id"))
                    .equals(("c", "job_id"))
                    .and(Expr::col(("j", "course_run_id")).equals(("r", "id"))),
            )
            .and_where(Expr::col(("a", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("a", "released_at")).is_null())
            .and_where(customer)
            .and_where(Expr::col(("a", "starts_at")).equals(("s", "starts_at")))
            .and_where(Expr::col(("a", "ends_at")).equals(("s", "ends_at")))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("o", "config"),
        ])
        .expr_as(Expr::col(("r", "teacher")).and(assigned), "instructor")
        .from_as(("private", "delivery_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("s", "id")),
        )
        .take()
}
pub(super) fn delivery_offers() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "course_run_id")])
        .from_as(("public", "jobs"), "j")
        .and_where(operational())
        .and_where(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_visible_jobs"), "v")
                .and_where(Expr::col(("v", "id")).equals(("j", "id")))
                .take(),
        ))
        .take()
}
pub(super) fn delivery_agreements() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("a", "sessions")])
        .from_as(("private", "delivery_offers"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed"))
                .and(Expr::col(("c", "lecturer_id")).eq(uid())),
        )
        .join_as(
            InnerJoin,
            ("private", "training_assignment_delivery"),
            "a",
            Expr::col(("a", "claim_id")).equals(("c", "id")),
        )
        .take()
}
// Expose only city and country for a listing. Full venue details stay private.
pub(super) fn delivery_places() -> SelectStatement {
    let defaults = Expr::col(("d", "defaults"));
    let config = Expr::col(("o", "config"));
    let venue = |value: Expr, field: &'static str| {
        value
            .binary(PgBinOper::GetJsonField, "venue")
            .binary(PgBinOper::CastJsonField, field)
    };
    Query::select()
        .column(("j", "id"))
        .expr_as(
            defaults.clone().binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .expr_as(venue(defaults.clone(), "city"), "city")
        .expr_as(venue(defaults, "country"), "country")
        .column(("d", "overrides_enabled"))
        .expr_as(
            config.clone().binary(PgBinOper::CastJsonField, "mode"),
            "slot_mode",
        )
        .expr_as(
            Func::cust("pg_catalog.jsonb_exists")
                .arg(config.clone())
                .arg("venue"),
            "has_venue",
        )
        .expr_as(venue(config.clone(), "city"), "slot_city")
        .expr_as(venue(config, "country"), "slot_country")
        .from_as(("private", "delivery_offers"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("p", "course_session_id"))
                .equals(("s", "id"))
                .and(Expr::col(("s", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("j", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("s", "id")),
        )
        .take()
}
