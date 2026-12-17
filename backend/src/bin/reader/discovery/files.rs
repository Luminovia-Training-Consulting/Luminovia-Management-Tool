use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn discovery_job_files() -> SelectStatement {
    let client = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").eq("client"))
        .take();
    let client = Expr::exists(client);
    Query::select()
        .expr_as(Expr::col(("a", "id")), "job_id")
        .expr_as(Expr::col(("s", "id")), "source_id")
        .columns([("s", "file_name"), ("s", "sha256")])
        .columns([
            ("a", "assigned"),
            ("a", "manager"),
            ("a", "teacher"),
            ("a", "courses"),
        ])
        .expr_as(client.clone(), "client")
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "building_block_sources"),
            "s",
            Expr::col(("s", "building_block_id")).equals(("t", "building_block_id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .and_where(Expr::col(("a", "manager")).or(Expr::col(("a", "assigned"))))
        .and_where(Expr::col(("a", "courses")).or(Expr::col(("a", "teacher")).and(client.not())))
        .take()
}

pub(super) fn discovery_sources() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .expr_as(Expr::col(("t", "id")), "template_id")
        .columns([
            ("t", "building_block_id"),
            ("t", "building_block_source_id"),
        ])
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .take()
}

pub(super) fn discovery_titles() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "job_id")), "id")
        .column(("j", "title"))
        .from_as(("private", "discovery_owned_index"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_unblocked_jobs"),
            "u",
            Expr::col(("u", "id")).equals(("a", "job_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "discovery_identity"),
            "i",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("i", "teacher"))
                .or(Expr::col(("i", "manager")).and(Expr::col(("i", "admin")))),
        )
        .take()
}

pub(super) fn discovery_favourites() -> SelectStatement {
    Query::select()
        .columns(["kind", "resource_id"])
        .from(("private", "personal_favourites"))
        .and_where(Expr::col("user_id").eq(uid()))
        .and_where(Expr::col("kind").is_in(["topic", "organisation"]))
        .take()
}

pub(super) fn discovery_assignment() -> SelectStatement {
    let manager = crate::commands::scalar_field("market_actor", "manager");
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "status"),
            ("c", "created_at"),
        ])
        .columns([
            ("p", "display_name"),
            ("j", "title"),
            ("j", "time_zone"),
            ("j", "delivery_type"),
            ("j", "description"),
        ])
        .expr_as(Expr::col(("d", "version")), "contract_version")
        .column(("c", "terms_version"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "contracts"),
            "d",
            Expr::col(("d", "id")).equals(("c", "contract_id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()).or(manager))
        .take()
}
