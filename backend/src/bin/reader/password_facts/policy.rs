use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn fallback() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "target")
        .expr_as(Expr::val(None::<String>).cast_as("text"), "mode")
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "registered_at",
        )
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "reserved_at",
        )
        .expr_as(Expr::val(false), "confirmed")
        .expr_as(Expr::val(false), "invited")
        .expr_as(Expr::val(false), "password_present")
        .expr_as(Expr::val(false), "temporary")
        .expr_as(Expr::val(false), "pending")
        .and_where(Expr::val(false))
        .take()
}

pub(super) fn gate() -> SelectStatement {
    let permitted = Query::select()
        .column("target")
        .from(("private", "identity_password_facts"))
        .and_where(Expr::col("registered_at").gte(Expr::col("reserved_at")))
        .and_where(
            Expr::col("mode")
                .eq("password")
                .and(Expr::col("temporary"))
                .and(Expr::col("confirmed"))
                .and(Expr::col("password_present"))
                .or(Expr::col("mode")
                    .eq("invite")
                    .and(Expr::col("invited"))
                    .and(
                        Expr::col("confirmed")
                            .not()
                            .or(Expr::col("password_present").not()),
                    )),
        )
        .take();
    Query::select()
        .column(("account_password_setup", "user_id"))
        .from(("private", "account_password_setup"))
        .and_where(Expr::col(("account_password_setup", "user_id")).in_subquery(permitted))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn password_policy_keeps_unavailable_facts_closed_and_gate_narrow() {
        let fallback = fallback().to_string(PostgresQueryBuilder);
        assert!(fallback.contains("WHERE FALSE"));
        assert!(fallback.contains(r#"AS "temporary""#));
        let gate = gate().to_string(PostgresQueryBuilder);
        assert!(gate.contains(r#""registered_at" >= "reserved_at""#));
        assert!(gate.contains("'password'"));
        assert!(gate.contains("'invite'"));
        assert!(gate.contains(r#""user_id" IN (SELECT "target""#));
        assert!(!gate.contains("encrypted_password"));
    }
}
