use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn has_role(profile: &'static str, roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals((profile, "id")))
            .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
            .take(),
    )
}

pub(super) fn account_target() -> SelectStatement {
    let authority = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
        .and_where(Expr::col(("r", "permission")).eq("users.roles.manage"))
        .take();
    let management_limited =
        has_role("a", &["management"]).and(has_role("p", &["admin", "management"]).not());
    let lower_roles = has_role(
        "a",
        &[
            "lecturer",
            "senior_lecturer",
            "client",
            "participant",
            "guest",
        ],
    )
    .and(
        has_role(
            "p",
            &[
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
                "client",
                "participant",
                "guest",
            ],
        )
        .not(),
    );
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_other_actor"),
            "a",
            Expr::col(("a", "target"))
                .equals(("p", "id"))
                .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id")))),
        )
        .and_where(Expr::col(("a", "kind")).eq("account"))
        .and_where(Expr::exists(authority))
        .and_where(
            has_role("a", &["admin"])
                .or(management_limited)
                .or(lower_roles),
        )
        .take()
}

pub(super) fn account_audit() -> SelectStatement {
    let hash = Func::cust("md5").arg(Func::cust("to_jsonb").arg(Expr::col("e")).cast_as("text"));
    Query::select()
        .expr_as(hash, "review_hash")
        .from_as(("public", "audit_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_account_target"),
            "t",
            Expr::col(("t", "id")).equals(("e", "actor_id")),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn account_preview_preserves_actor_authority_and_audit_hash() {
        let target = account_target().to_string(PostgresQueryBuilder);
        assert!(target.contains("'users.roles.manage'"));
        assert!(target.contains("'admin'"));
        assert!(target.contains("'management'"));
        assert!(target.contains("'senior_lecturer'"));
        assert!(target.contains(r#""p"."id" <> "a"."id""#));
        let audit = account_audit().to_string(PostgresQueryBuilder);
        assert!(
            audit.contains("md5(")
                && audit.contains("to_jsonb(\"e\")")
                && audit.contains("AS \"review_hash\"")
        );
        assert!(audit.contains(r#""t"."id" = "e"."actor_id""#));
    }
}
