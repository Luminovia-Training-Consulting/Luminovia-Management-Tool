use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn scope_value(field: &'static str) -> SelectStatement {
    Query::select()
        .column(field)
        .from(("private", "identity_scope"))
        .take()
}

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let academy = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "academy_account_requests"), "a")
        .and_where(Expr::col(("a", "id")).equals(("s", "request_id")))
        .and_where(Expr::col(("a", "installation_id")).equals(("s", "installation_id")))
        .and_where(Expr::col(("a", "actor_id")).equals(("s", "actor")))
        .and_where(Expr::col(("a", "status")).eq("reserved"))
        .and_where(Expr::col(("a", "role")).equals(("user_roles", "role")))
        .and_where(
            Func::cust("pg_catalog.lower")
                .arg(Expr::col(("u", "email")))
                .eq(Expr::col(("a", "email"))),
        )
        .and_where(Expr::col(("u", "created_at")).gte(Expr::col(("a", "created_at"))))
        .take();
    let creation = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "account_creation_requests"), "c")
        .and_where(Expr::col(("c", "id")).equals(("s", "request_id")))
        .and_where(Expr::col(("c", "actor_id")).equals(("s", "actor")))
        .and_where(Expr::col(("c", "status")).eq("reserved"))
        .and_where(Expr::col(("c", "requested_role")).equals(("user_roles", "role")))
        .and_where(
            Func::cust("pg_catalog.lower")
                .arg(Expr::col(("u", "email")))
                .eq(Expr::col(("c", "email"))),
        )
        .take();
    let invitation = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "invitation_requests"), "i")
        .and_where(Expr::col(("i", "id")).equals(("s", "invitation")))
        .and_where(Expr::col(("i", "actor_id")).equals(("s", "actor")))
        .and_where(Expr::col(("i", "status")).eq("reserved"))
        .and_where(Expr::col(("i", "requested_role")).equals(("user_roles", "role")))
        .and_where(
            Func::cust("pg_catalog.lower")
                .arg(Expr::col(("u", "email")))
                .eq(Expr::col(("i", "email"))),
        )
        .take();
    let assign_authorized = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "identity_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("s", "target")),
        )
        .and_where(Expr::col(("user_roles", "user_id")).equals(("s", "target")))
        .and_where(
            Expr::col(("s", "op"))
                .eq("academy")
                .and(Expr::exists(academy))
                .or(Expr::col(("s", "op"))
                    .eq("creation")
                    .and(Expr::exists(creation)))
                .or(Expr::col(("s", "op"))
                    .eq("invitation")
                    .and(Expr::exists(invitation))),
        )
        .take();
    let assign = Query::select()
        .columns(["user_id", "role"])
        .from(("public", "user_roles"))
        .and_where(Expr::col("role").is_in([
            "admin",
            "management",
            "senior_lecturer",
            "lecturer",
            "client",
            "participant",
            "guest",
        ]))
        .and_where(Expr::exists(assign_authorized))
        .take();

    let org = Query::select()
        .column("id")
        .expr_as(Expr::val(true), "lock_only")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("id").in_subquery(scope_value("org")))
        .take();
    let course = Query::select()
        .columns(["id", "organisation_id"])
        .expr_as(Expr::val(true), "lock_only")
        .from(("public", "course_runs"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("course")
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").is_in(["reserve", "academy"]))
                    .take(),
            ),
        )
        .take();
    let class = Query::select()
        .columns(["id", "organisation_id"])
        .expr_as(Expr::val(true), "lock_only")
        .from(("private", "course_classes"))
        .and_where(
            Expr::col("organisation_id").in_subquery(
                Query::select()
                    .column("org")
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").is_in(["invitation", "creation"]))
                    .take(),
            ),
        )
        .take();

    vec![
        ("assign", assign, "insert"),
        ("org", org, "select,update(lock_only)"),
        ("course", course, "select,update(lock_only)"),
        ("class", class, "select,update(lock_only)"),
    ]
}
