use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn manager() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("manager")
                .from(("private", "market_actor"))
                .take()
                .into(),
        ),
    )
}
pub(super) fn release_managers() -> SelectStatement {
    let target = Query::select()
        .expr(Expr::val(1))
        .from(("private", "release_target"))
        .take();
    let roles = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("r", "permission")).eq("jobs.manage"))
        .take();
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(Expr::exists(target))
        .and_where(Expr::exists(roles))
        .take()
}
pub(super) fn release_successors() -> SelectStatement {
    let roles = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "room_id")
        .columns([("c", "lecturer_id"), ("c", "created_at"), ("c", "id")])
        .from_as(("private", "release_target"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "job_id"))
                .equals(("a", "job_id"))
                .and(Expr::col(("r", "kind")).eq("lecturer_course")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("a", "job_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("m", "user_id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active")).eq(true)),
        )
        .and_where(Expr::exists(roles))
        .take()
}
pub(super) fn handover_claims() -> SelectStatement {
    let billed = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "accounting_customer_items"), "x")
        .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
        .take();
    let occupied = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "other")
        .and_where(Expr::col(("other", "job_id")).equals(("c", "job_id")))
        .and_where(Expr::col(("other", "status")).eq("confirmed"))
        .and_where(Expr::col(("other", "id")).ne(Expr::col(("c", "id"))))
        .take();
    let block = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "training_block_imports"), "b")
        .and_where(Expr::col(("b", "job_id")).equals(("c", "job_id")))
        .take();
    let courses = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("courses.manage"))
        .take();
    let staff = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["admin", "management"]))
        .take();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
            ("c", "invoiced"),
            ("c", "emergency"),
        ])
        .expr_as(Expr::col(("j", "status")), "job_status")
        .expr_as(Expr::exists(billed), "billed")
        .expr_as(Expr::exists(occupied), "occupied")
        .expr_as(Expr::exists(block), "block")
        .expr_as(Expr::exists(courses), "courses")
        .expr_as(Expr::exists(staff), "staff")
        .from_as(("private", "release_claims_v2"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(manager())
        .take()
}
pub(super) fn handover_sessions() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "released_at"),
        ])
        .from_as(("private", "handover_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn handover_blocks() -> SelectStatement {
    Query::select()
        .columns(["job_id", "provisional", "authorized_publication"])
        .from(("private", "training_block_imports"))
        .and_where(manager())
        .take()
}
pub(super) fn handover_training_ends() -> SelectStatement {
    let reserved = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "training_block_responses"), "r")
        .and_where(Expr::col(("r", "job_id")).equals(("b", "job_id")))
        .and_where(Expr::col(("r", "lecturer_id")).equals(("q", "lecturer_id")))
        .and_where(Expr::col(("r", "response")).eq("reserved"))
        .take();
    let active = Query::select()
        .column(("x", "ends_at"))
        .from_as(("private", "training_block_imports"), "other")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("other", "job_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("q", "lecturer_id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "x",
            Expr::col(("x", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("x", "released_at")).is_null()),
        )
        .and_where(Expr::col(("other", "job_id")).ne(Expr::col(("b", "job_id"))))
        .and_where(Expr::col(("other", "organisation_id")).equals(("b", "organisation_id")))
        .and_where(Expr::col(("other", "module_key")).equals(("b", "module_key")))
        .take();
    Query::select()
        .columns([("b", "job_id"), ("q", "lecturer_id"), ("q", "state")])
        .expr_as(Expr::exists(reserved), "reserved")
        .expr(Expr::col(("s", "ends_at")))
        .from_as(("private", "training_block_imports"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "training_module_qualifications"),
            "q",
            Expr::col(("q", "organisation_id"))
                .equals(("b", "organisation_id"))
                .and(Expr::col(("q", "module_key")).equals(("b", "module_key"))),
        )
        .join_lateral(JoinType::LeftJoin, active, "s", Expr::val(true))
        .and_where(manager())
        .take()
}
