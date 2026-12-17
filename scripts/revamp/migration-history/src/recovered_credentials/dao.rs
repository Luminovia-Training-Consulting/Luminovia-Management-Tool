//! Typed PostgreSQL credential lookups for the recovery verifier.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};

pub(super) const ROLES: [&str; 5] = [
    "postgres",
    "supabase_admin",
    "authenticator",
    "supabase_auth_admin",
    "supabase_storage_admin",
];

pub(super) fn fixture() -> String {
    Query::select()
        .column("rolpassword")
        .from(("pg_catalog", "pg_authid"))
        .and_where(Expr::col("rolname").eq("fictional_login"))
        .to_string(PostgresQueryBuilder)
}

pub(super) fn query(accounts: &[(String, String)]) -> String {
    let mut sql = Query::select()
        .columns(["rolname", "rolpassword"])
        .from(("pg_catalog", "pg_authid"))
        .and_where(Expr::col("rolname").is_in(ROLES))
        .to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    if !accounts.is_empty() {
        let pairs = accounts
            .iter()
            .fold(sea_query::Cond::any(), |pairs, (id, email)| {
                pairs.add(
                    Expr::col("id")
                        .eq(Expr::val(id.as_str()).cast_as("uuid"))
                        .and(Expr::col("email").eq(email.as_str())),
                )
            });
        sql.push_str(
            &Query::select()
                .columns(["id", "encrypted_password"])
                .from(("auth", "users"))
                .cond_where(pairs)
                .to_string(PostgresQueryBuilder),
        );
        sql.push_str(";\n");
    }
    sql
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roles_only_does_not_require_auth_schema() {
        let sql = query(&[]);
        assert_eq!(sql.lines().count(), 1);
        assert!(ROLES.iter().all(|role| sql.contains(role)));
        assert!(!sql.contains("users"));
    }
    #[test]
    fn accounts_are_read_together_and_literals_are_escaped() {
        let sql = query(&[
            ("a".into(), "name'o@example.invalid".into()),
            ("b".into(), "two@example.invalid".into()),
        ]);
        assert_eq!(sql.lines().count(), 2);
        assert!(sql.contains(r"E'name\'o@example.invalid'") && sql.contains("two@example.invalid"));
        assert!(!sql.contains("crypt("));
    }
}
