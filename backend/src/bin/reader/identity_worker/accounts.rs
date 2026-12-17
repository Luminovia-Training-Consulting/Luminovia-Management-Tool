use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let reserve = Query::select()
        .columns([
            "id",
            "installation_id",
            "actor_id",
            "request_id",
            "email",
            "display_name",
            "role",
            "organisation_id",
            "mode",
            "company_invitation",
            "delivery_course_bound",
            "delivery_course_id",
        ])
        .from(("private", "academy_account_requests"))
        .and_where(Expr::col("role").eq("participant"))
        .and_where(Expr::col("mode").eq("invite"))
        .and_where(Expr::col("company_invitation"))
        .and_where(Expr::col("delivery_course_bound"))
        .and_where(
            Expr::tuple([
                Expr::col("installation_id"),
                Expr::col("actor_id"),
                Expr::col("request_id"),
                Expr::col("email"),
                Expr::col("organisation_id"),
                Expr::col("delivery_course_id"),
            ])
            .in_subquery(
                Query::select()
                    .columns([
                        "installation_id",
                        "actor",
                        "request_id",
                        "mail",
                        "org",
                        "course",
                    ])
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").eq("reserve"))
                    .take(),
            ),
        )
        .take();
    let user_scope = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "identity_scope"), "s")
        .and_where(
            Expr::col(("users", "id"))
                .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))])
                .or(Expr::col(("s", "op"))
                    .is_in(["reserve", "academy", "reject"])
                    .and(
                        Expr::from(Func::cust("lower").arg(Expr::col(("users", "email"))))
                            .eq(Expr::col(("s", "mail"))),
                    )),
        )
        .take();
    let users = Query::select()
        .columns([
            ("users", "id"),
            ("users", "email"),
            ("users", "email_confirmed_at"),
            ("users", "created_at"),
        ])
        .expr_as(Expr::val(true), "lock_only")
        .from(("auth", "users"))
        .and_where(Expr::exists(user_scope))
        .take();
    let profile_scope = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "identity_scope"), "s")
        .and_where(
            Expr::col(("profiles", "id"))
                .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
        )
        .take();
    let profile = Query::select()
        .columns([
            ("profiles", "id"),
            ("profiles", "active"),
            ("profiles", "display_name"),
            ("profiles", "luminovia_user_id"),
        ])
        .from(("public", "profiles"))
        .and_where(Expr::exists(profile_scope))
        .take();
    let role_scope = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "identity_scope"), "s")
        .and_where(
            Expr::col(("user_roles", "user_id"))
                .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
        )
        .take();
    let roles = Query::select()
        .columns([("user_roles", "user_id"), ("user_roles", "role")])
        .expr_as(Expr::val(true), "lock_only")
        .from(("public", "user_roles"))
        .and_where(Expr::exists(role_scope))
        .take();
    vec![
        (
            "reserve",
            reserve,
            "select(id),insert(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id)",
        ),
        ("users", users, "select,update(lock_only)"),
        ("profile", profile, "select,update(display_name)"),
        ("roles", roles, "select,update(lock_only)"),
    ]
}
