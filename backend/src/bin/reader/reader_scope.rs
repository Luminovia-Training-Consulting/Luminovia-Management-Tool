//! Shared read predicates. Keep identity scalar so ambiguous identities fail closed.
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn grant(permission: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(permission))
            .take(),
    )
}

/// Both teaching roles qualify. The caller applies activity and visibility rules.
pub(super) fn lecturer(profile: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(profile))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    )
}

pub(super) fn operational() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take()
                .into(),
        ),
    )
}

/// Active profiles eligible to receive assignment management notices.
pub(super) fn job_managers(target: sea_query::SelectStatement) -> sea_query::SelectStatement {
    use sea_query::JoinType;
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

/// Check the current reader's roles without exposing another profile.
pub(super) fn teaching_role() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    )
}
