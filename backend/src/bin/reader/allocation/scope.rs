//! Allocation actor pins, target lecturer facts, and contracts.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

fn role(role_name: &'static str) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq(role_name))
            .take(),
    )
}

pub(super) fn offer_id() -> Expr {
    setting_uuid("luminovia.offer_id")
}

pub(super) fn teacher_id() -> Expr {
    setting_uuid("luminovia.teacher_id")
}

pub(super) fn allocation_scope() -> SelectStatement {
    let offer = offer_id();
    let teacher = teacher_id();
    let replacement_target = exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "release_target"))
            .and_where(Expr::col("job_id").eq(offer.clone()))
            .take(),
    );
    let claim_job = path()
        .eq("/rpc/claim_job")
        .and(Expr::col(("a", "teacher")).or(Expr::col(("a", "manager")).and(role("admin"))))
        .and(Expr::col(("a", "id")).eq(teacher.clone()));
    let replacement = path()
        .is_in(["/rpc/claim_replacement", "/rpc/respond_job_substitution"])
        .and(Expr::col(("a", "teacher")))
        .and(Expr::col(("a", "id")).eq(teacher.clone()))
        .and(replacement_target);
    let manager_path = Expr::col(("a", "manager")).and(path().is_in([
        "/rpc/confirm_training_block_assignment",
        "/rpc/manual_assign_job",
        "/rpc/manual_assign_job_with_exception",
        "/rpc/replace_job_lecturer",
    ]));
    Query::select()
        .expr_as(Expr::col(("a", "id")), "actor")
        .column(("a", "manager"))
        .expr_as(offer, "offer")
        .expr_as(teacher, "teacher")
        .from_as(("private", "market_actor"), "a")
        .and_where(claim_job.or(replacement).or(manager_path))
        .take()
}

pub(super) fn allocation_person() -> SelectStatement {
    let senior = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
            .take(),
    );
    let teacher = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let admin = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("admin"))
            .take(),
    );
    let (exempt, cv) = lecturer_requirements();
    Query::select()
        .columns([("p", "id"), ("p", "active")])
        .expr_as(senior, "senior")
        .expr_as(teacher, "teacher")
        .expr_as(admin, "admin")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
        ])
        .expr_as(Expr::col(("c", "version")), "compensation_version")
        .expr_as(exempt, "exempt")
        .expr_as(cv, "cv")
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("a", "teacher")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id")).equals(("p", "id")),
        )
        .take()
}

pub(super) fn allocation_contracts() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "parent_contract_id"),
            ("c", "version"),
            ("c", "effective_from"),
            ("c", "expires_at"),
            ("c", "status"),
            ("c", "revoked_at"),
        ])
        .from_as(("public", "contracts"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("a", "teacher")).equals(("c", "user_id")),
        )
        .take()
}

/// Both views bind the lecturer to alias p.
pub(crate) fn lecturer_requirements() -> (Expr, Expr) {
    let exempt = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lecturer_takeover_exemptions"), "x")
            .and_where(Expr::col(("x", "lecturer_id")).equals(("p", "id")))
            .take(),
    );
    let cv = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id")))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .and_where(Expr::col(("d", "owner_id")).equals(("p", "id")))
            .and_where(Expr::col(("d", "kind")).eq("cv"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .take(),
    );
    (exempt, cv)
}
