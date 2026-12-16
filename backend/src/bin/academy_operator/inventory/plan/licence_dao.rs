//! Historical Compose snapshots use psql, so SeaQuery renders the already
//! validated installation terms directly into the read-only statement.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, extension::postgres::PgExpr,
};

pub(super) fn licence(id: &str, edition: &str, release: &str, exact_json: Option<&str>) -> String {
    let installation = ("identity", "installation_id");
    let terms = Expr::col(("licence", "terms"));
    let commit = terms.clone().cast_json_field("release_commit");
    let receipt = Func::cust("pg_catalog.jsonb_build_object")
        .arg("installation_id")
        .arg(Expr::col(installation))
        .arg("edition")
        .arg(Expr::col(("identity", "edition")))
        .arg("release_commit")
        .arg(commit.clone())
        .arg("database_time")
        .arg(Func::cust("pg_catalog.statement_timestamp"))
        .arg("licence_starts_at")
        .arg(Expr::col(("licence", "starts_at")))
        .arg("licence_expires_at")
        .arg(Expr::col(("licence", "expires_at")))
        .arg("licence_grace_until")
        .arg(Expr::col(("licence", "grace_until")))
        .arg("access_release")
        .arg(Expr::col(("access", "release_commit")));
    let mut query = Query::select();
    query
        .expr(receipt)
        .from_as(("private", "installation_identity"), "identity")
        .join_as(
            JoinType::InnerJoin,
            ("private", "installation_verified_licence"),
            "licence",
            Expr::col(("licence", "installation_id")).equals(installation),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "academy_course_access"),
            "access",
            Expr::col(("access", "installation_id")).equals(installation),
        )
        .and_where(Expr::col(("identity", "singleton")))
        .and_where(Expr::col(installation).eq(Expr::val(id.to_owned()).cast_as("uuid")))
        .and_where(Expr::col(("identity", "edition")).eq(edition.to_owned()))
        .and_where(commit.eq(release.to_owned()));
    if let Some(json) = exact_json {
        query.and_where(terms.eq(Expr::val(json.to_owned()).cast_as("jsonb")));
    }
    query.to_string(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::licence;

    #[test]
    fn exact_terms_are_optional_but_release_and_installation_always_match() {
        let id = "11111111-1111-4111-8111-111111111111";
        let release = "a".repeat(40);
        let edition = "customer-managed";
        let ordinary = licence(id, edition, &release, None);
        let exact = licence(
            id,
            edition,
            &release,
            Some(r#"{"edition":"customer-managed"}"#),
        );
        for sql in [&ordinary, &exact] {
            assert!(sql.contains(id) && sql.contains(edition) && sql.contains(&release));
            assert!(sql.contains("LEFT JOIN") && sql.contains("academy_course_access"));
            assert!(sql.contains("pg_catalog.statement_timestamp()"));
            assert_eq!(sql.matches("->>").count(), 2);
            assert!(!sql.contains(';'));
            for field in [
                "installation_id",
                "edition",
                "release_commit",
                "database_time",
                "licence_starts_at",
                "licence_expires_at",
                "licence_grace_until",
                "access_release",
            ] {
                assert!(sql.contains(&format!("'{field}'")));
            }
        }
        assert!(!ordinary.contains(" AS jsonb"));
        assert!(exact.contains(" AS jsonb"));
    }
}
