use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn rooms() -> SelectStatement {
    Query::select()
        .columns([("r", "id")])
        .expr_as(Expr::val(true), "lock_only")
        .from_as(("public", "chat_rooms"), "r")
        .and_where(
            Expr::col(("r", "owner_id")).in_subquery(
                Query::select()
                    .column("target_id")
                    .from(("private", "removal_dependent_target"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn staff() -> SelectStatement {
    let privileged = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
        .and_where(Expr::col(("u", "role")).is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    Query::select()
        .columns([("m", "room_id"), ("m", "user_id")])
        .from_as(("public", "chat_members"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "removal_dependent_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("m", "room_id")),
        )
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(Expr::exists(privileged))
        .take()
}

pub(super) fn owner_limits() -> SelectStatement {
    let privileged_other = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
        .and_where(Expr::col(("u", "role")).is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    let successor = Query::select()
        .column(("m", "user_id"))
        .from_as(("public", "chat_members"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("m", "room_id")).equals(("r", "id")))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(Expr::col(("m", "user_id")).ne(Expr::col(("t", "target_id"))))
        .and_where(Expr::exists(privileged_other))
        .order_by(("m", "user_id"), sea_query::Order::Asc)
        .limit(1)
        .take();
    let successor = Expr::SubQuery(None, Box::new(successor.into()));
    let target = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "removal_dependent_target"), "t")
        .and_where(
            Expr::col(("r", "owner_id"))
                .equals(("t", "target_id"))
                .or(crate::commands::distinct(Expr::col(("r", "owner_id")), successor).not()),
        )
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "owner_id")])
        .from_as(("public", "chat_rooms"), "r")
        .and_where(Expr::exists(target))
        .take()
}

pub(super) fn owners() -> SelectStatement {
    Query::select()
        .columns([
            ("removal_dependent_owner_limits", "id"),
            ("removal_dependent_owner_limits", "owner_id"),
        ])
        .from(("private", "removal_dependent_owner_limits"))
        .and_where(
            Expr::col(("removal_dependent_owner_limits", "owner_id")).in_subquery(
                Query::select()
                    .column("target_id")
                    .from(("private", "removal_dependent_target"))
                    .take(),
            ),
        )
        .take()
}
