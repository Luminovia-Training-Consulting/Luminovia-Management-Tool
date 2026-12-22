//! Input-free SQL templates for the legacy local-reset controller.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, OnConflict, PostgresQueryBuilder, Query, SelectStatement,
    UnionType,
};
use serde_json::{Value, json};

const USER: &str = "__luminovia_reset_user_uuid__";
const SESSION: &str = "__luminovia_reset_session_uuid__";

fn uuid(marker: &'static str) -> Expr {
    Expr::val(marker).cast_as("uuid")
}

fn admin() -> [String; 2] {
    let sql = Query::insert()
        .into_table(("public", "user_roles"))
        .columns(["user_id", "role"])
        .values_panic([uuid(USER), Expr::val("admin")])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .to_string(PostgresQueryBuilder);
    let Some((prefix, suffix)) = sql.split_once(USER) else {
        panic!("missing fixed user UUID slot");
    };
    [prefix.to_owned(), format!("{suffix};\n")]
}

fn identity() -> [String; 3] {
    let sql = crate::capture_dao::stream(
        Query::select()
            .columns([("s", "created_at"), ("s", "not_after")])
            .expr_as(Func::cust("pg_catalog.statement_timestamp"), "observed_at")
            .from_as(("public", "user_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("r", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("r", "user_id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "sessions"),
                "s",
                Expr::col(("s", "user_id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("u", "id")).eq(uuid(USER)))
            .and_where(Expr::col(("s", "id")).eq(uuid(SESSION)))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .limit(2)
            .take(),
        None,
    );
    let Some((prefix, tail)) = sql.split_once(USER) else {
        panic!("missing fixed user UUID slot");
    };
    let Some((between, suffix)) = tail.split_once(SESSION) else {
        panic!("missing fixed session UUID slot");
    };
    [prefix.to_owned(), between.to_owned(), suffix.to_owned()]
}

// A single snapshot must prove that exactly the expected user and role
// exist and both other domains are empty. Never return their contents.
fn facts(schema: &'static str, table: &'static str, fields: &[&'static str]) -> SelectStatement {
    let record = Func::cust("pg_catalog.json_build_array")
        .args(std::iter::once(Expr::val(table)).chain(fields.iter().copied().map(Expr::col)));
    Query::select()
        .expr_as(record, "fact")
        .from((schema, table))
        .limit(if fields.is_empty() { 1 } else { 2 })
        .take()
}

fn inventory() -> String {
    let mut query = Query::select();
    query
        .column("fact")
        .from_subquery(facts("auth", "users", &["id"]), "account");
    for projection in [
        facts("public", "user_roles", &["user_id", "role"]),
        facts("storage", "objects", &[]),
        facts("public", "organisations", &[]),
    ] {
        query.union(UnionType::All, projection);
    }
    format!("{};\n", query.to_string(PostgresQueryBuilder))
}

pub(crate) fn plan() -> Value {
    let reload = Query::select()
        .expr(
            Func::cust("pg_catalog.pg_notify")
                .arg("pgrst")
                .arg("reload schema"),
        )
        .to_string(PostgresQueryBuilder);
    let quota = Query::update()
        .table(("private", "document_storage_limits"))
        .values([
            ("total_quota_bytes", Expr::val(10_737_418_240_i64)),
            ("owner_quota_bytes", Expr::val(1_073_741_824_i64)),
        ])
        .and_where(Expr::col("singleton"))
        .returning(Query::returning().columns(["singleton"]))
        .to_string(PostgresQueryBuilder);
    json!({
        "bootstrap": crate::journal_dao::bootstrap(),
        "reload": format!("{reload};\n"),
        "quota": format!("{quota};\n"),
        "admin": admin(),
        "identity": identity(),
        "inventory": inventory(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_uuid_slots_are_ordered_and_bound_to_uuid_casts() {
        let [first, middle, last] = identity();
        let sql = format!("{first}user-fact{middle}session-fact{last}");
        assert!(sql.contains(
            r#""u"."id" = CAST('user-fact' AS uuid) AND "s"."id" = CAST('session-fact' AS uuid)"#
        ));
        assert!(sql.contains(r#"pg_catalog.statement_timestamp() AS "observed_at""#));
        assert!(
            sql.contains(r#""p"."active""#)
                && sql.contains(r#""u"."email_confirmed_at" IS NOT NULL"#)
        );
        assert!(sql.contains(r#""r"."role" = 'admin'"#));
        let [prefix, suffix] = admin();
        let insert = format!("{prefix}user-fact{suffix}");
        assert!(insert.contains("CAST('user-fact' AS uuid), 'admin'"));
        assert!(insert.contains("DO NOTHING"));
        assert!(!insert.contains("owner"));
    }

    #[test]
    fn reset_checks_bound_results_without_counting_tables() {
        let plan = plan();
        assert_eq!(plan.as_object().unwrap().len(), 6);
        assert_eq!(plan["bootstrap"], crate::journal_dao::bootstrap());
        assert_eq!(
            plan["reload"],
            "SELECT pg_catalog.pg_notify('pgrst', 'reload schema');\n"
        );
        let quota = plan["quota"].as_str().unwrap();
        assert!(
            quota
                .contains(r#""total_quota_bytes" = 10737418240, "owner_quota_bytes" = 1073741824"#)
        );
        assert!(quota.ends_with("WHERE \"singleton\" RETURNING \"singleton\";\n"));
        let sql = plan["inventory"].as_str().unwrap();
        for field in ["users", "user_roles", "objects", "organisations"] {
            assert!(sql.contains(&format!("json_build_array('{field}'")));
        }
        assert_eq!(sql.matches("LIMIT 2").count(), 2);
        assert_eq!(sql.matches("LIMIT 1").count(), 2);
        assert_eq!(sql.matches("UNION ALL").count(), 3);
    }
}
