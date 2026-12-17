use sea_query::extension::postgres::PgBinOper;
use sea_query::{
    BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    WithClause,
};

fn current_setting(name: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .arg(name)
        .arg(true)
        .into()
}

fn json_header(field: &'static str) -> Expr {
    Expr::col(("headers", "body")).binary(BinOper::Custom("->>"), field)
}

fn parse_uuid(field: &'static str) -> Expr {
    let value = json_header(field);
    Expr::case(
        value.clone().binary(
            PgBinOper::Regex,
            "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
        ),
        value.cast_as("uuid"),
    )
    .finally(Expr::val(None::<String>).cast_as("uuid"))
    .into()
}

fn cte(name: &'static str, query: SelectStatement, materialized: bool) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).query(query);
    if materialized {
        cte.materialized(true);
    }
    cte
}

pub(super) fn statement(accounts: bool) -> SelectStatement {
    let headers = Query::select()
        .expr_as(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(current_setting("request.headers"))
                    .arg(""),
            )
            .cast_as("jsonb"),
            "body",
        )
        .take();
    let ids = Query::select()
        .expr_as(parse_uuid("x-luminovia-removal-permit"), "permit_id")
        .expr_as(parse_uuid("x-luminovia-removal-operation"), "operation_id")
        .from("headers")
        .take();

    let expected_object = Func::cust("pg_catalog.jsonb_build_array").arg(
        Func::cust("pg_catalog.jsonb_build_object")
            .arg("bucket")
            .arg(Expr::col(("m", "bucket")))
            .arg("path")
            .arg(Expr::col(("m", "path"))),
    );
    Query::select()
        .columns([("m", "bucket"), ("m", "path")])
        .expr_as(Expr::col(("o", "applied")).not(), "removable")
        .from("ids")
        .join_as(
            JoinType::InnerJoin,
            ("private", "native_removal_storage_permits"),
            "m",
            Expr::col(("m", "permit_id")).equals(("ids", "permit_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_permits"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "permit_id"))
                .and(Expr::col(("p", "operation_id")).equals(("ids", "operation_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_operations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("p", "operation_id"))
                .and(Expr::col(("o", "actor_id")).equals(("p", "actor_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            Expr::tuple([Expr::col(("f", "bucket")), Expr::col(("f", "path"))]).eq(Expr::tuple([
                Expr::col(("m", "bucket")),
                Expr::col(("m", "path")),
            ])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("storage", "buckets"),
            "b",
            Expr::col(("b", "id"))
                .equals(("m", "bucket"))
                .and(super::preflight::nonpublic()),
        )
        .and_where(
            Expr::custom_keyword("SESSION_USER")
                .eq(Expr::val("supabase_storage_admin").cast_as("name")),
        )
        .and_where(
            Expr::custom_keyword("CURRENT_USER")
                .eq(Expr::val("luminovia_removal_storage").cast_as("name")),
        )
        .and_where(current_setting("role").eq("luminovia_removal_storage"))
        .and_where(current_setting("request.method").is_in(["GET", "DELETE"]))
        .and_where(Expr::col(("p", "expires_at")).gt(Func::cust("pg_catalog.statement_timestamp")))
        .and_where(Expr::col(("o", "status")).is_in(["pending", "failed"]))
        .and_where(if accounts {
            Expr::col(("o", "kind")).ne("payment")
        } else {
            Expr::col(("o", "kind")).is_not_in(["account", "payment"])
        })
        .and_where(super::preflight::unversioned())
        .and_where(Expr::col(("o", "objects")).binary(PgBinOper::Contains, expected_object))
        .with_cte(
            WithClause::new()
                .cte(
                    CommonTableExpression::new()
                        .table_name("headers")
                        .materialized(true)
                        .query(headers)
                        .to_owned(),
                )
                .cte(cte("ids", ids, false))
                .to_owned(),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn access_is_bound_to_permit_operation_and_unapplied_object() {
        let sql = statement(false)
            .to_string(PostgresQueryBuilder)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for expected in [
            r#""headers" AS MATERIALIZED"#,
            r#""ids" AS"#,
            "x-luminovia-removal-permit",
            "x-luminovia-removal-operation",
            r#""p"."operation_id" = "ids"."operation_id""#,
            r#""o"."actor_id" = "p"."actor_id""#,
            "supabase_storage_admin",
            "luminovia_removal_storage",
            "versioning_status",
            r#""o"."kind" NOT IN ('account', 'payment')"#,
            r#"NOT "o"."applied" AS "removable""#,
        ] {
            assert!(sql.contains(expected), "{expected} missing from {sql}");
        }
    }

    #[test]
    fn account_mode_excludes_only_payment_operations() {
        let sql = statement(true).to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""o"."kind" <> 'payment'"#));
        assert!(!sql.contains("'account'"));
    }
}
