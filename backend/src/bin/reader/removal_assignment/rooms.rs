use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn rooms() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "owner_id")])
        .expr_as(Expr::val(true), "lock_only")
        .from_as(("public", "chat_rooms"), "r")
        .and_where(Expr::col(("r", "kind")).eq("lecturer_course"))
        .and_where(
            Expr::col(("r", "job_id")).in_subquery(
                Query::select()
                    .column("job_id")
                    .from(("private", "removal_assignment_release"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn member_limits() -> SelectStatement {
    Query::select()
        .columns([("m", "room_id"), ("m", "user_id"), ("m", "removed_at")])
        .from_as(("public", "chat_members"), "m")
        .and_where(Expr::col(("m", "removed_at")).is_null().or(
            Expr::col(("m", "removed_at")).between(
                sea_query::Func::cust("pg_catalog.transaction_timestamp"),
                sea_query::Func::cust("pg_catalog.clock_timestamp"),
            ),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "removal_assignment_departed"), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "chat_rooms"),
                    "r",
                    Expr::col(("r", "job_id"))
                        .equals(("x", "job_id"))
                        .and(Expr::col(("r", "kind")).eq("lecturer_course")),
                )
                .and_where(Expr::col(("r", "id")).equals(("m", "room_id")))
                .and_where(Expr::col(("m", "user_id")).equals(("x", "lecturer_id")))
                .take(),
        ))
        .take()
}

pub(super) fn members() -> SelectStatement {
    Query::select()
        .columns([
            ("removal_assignment_member_limits", "room_id"),
            ("removal_assignment_member_limits", "user_id"),
            ("removal_assignment_member_limits", "removed_at"),
        ])
        .from(("private", "removal_assignment_member_limits"))
        .and_where(Expr::col(("removal_assignment_member_limits", "removed_at")).is_null())
        .take()
}

pub(super) fn successors() -> SelectStatement {
    let allowed_role = Query::select()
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
        .columns([("c", "id"), ("c", "lecturer_id"), ("c", "created_at")])
        .from_as(("private", "removal_assignment_departed"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "job_id"))
                .equals(("x", "job_id"))
                .and(Expr::col(("r", "kind")).eq("lecturer_course")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("r", "job_id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "user_id")).equals(("c", "lecturer_id")))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::exists(allowed_role))
        .take()
}

pub(super) fn owner_limits() -> SelectStatement {
    let successor = Query::select()
        .column(("s", "lecturer_id"))
        .from_as(("private", "removal_assignment_successors"), "s")
        .and_where(Expr::col(("s", "room_id")).equals(("r", "id")))
        .order_by(("s", "created_at"), sea_query::Order::Asc)
        .order_by(("s", "id"), sea_query::Order::Asc)
        .limit(1)
        .take();
    let successor = Expr::SubQuery(None, Box::new(successor.into()));
    let departed = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "removal_assignment_departed"), "x")
        .and_where(Expr::col(("x", "job_id")).equals(("r", "job_id")))
        .and_where(
            Expr::col(("r", "owner_id"))
                .equals(("x", "lecturer_id"))
                .or(crate::commands::distinct(Expr::col(("r", "owner_id")), successor).not()),
        )
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "owner_id")])
        .from_as(("public", "chat_rooms"), "r")
        .and_where(Expr::col(("r", "kind")).eq("lecturer_course"))
        .and_where(Expr::exists(departed))
        .take()
}

pub(super) fn owners() -> SelectStatement {
    Query::select()
        .columns([
            ("removal_assignment_owner_limits", "id"),
            ("removal_assignment_owner_limits", "owner_id"),
        ])
        .from(("private", "removal_assignment_owner_limits"))
        .and_where(
            Expr::col(("removal_assignment_owner_limits", "owner_id")).in_subquery(
                Query::select()
                    .column("lecturer_id")
                    .from(("private", "removal_assignment_departed"))
                    .take(),
            ),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn room_removal_keeps_lock_and_successor_guards() {
        let room = rooms().to_string(PostgresQueryBuilder);
        assert!(room.contains(r#"TRUE AS "lock_only""#));
        assert!(room.contains(r#"'lecturer_course'"#));
        let limits = member_limits().to_string(PostgresQueryBuilder);
        assert!(limits.contains("transaction_timestamp()") && limits.contains("clock_timestamp()"));
        let owners = owner_limits().to_string(PostgresQueryBuilder);
        assert!(owners.contains("IS DISTINCT FROM") && owners.contains("ORDER BY"));
        assert!(owners.contains("LIMIT 1"));
    }
}
