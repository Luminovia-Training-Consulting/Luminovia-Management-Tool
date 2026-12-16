use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgFunc,
};

pub(super) fn targets() -> String {
    let member = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_depend"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_extension"),
            "e",
            Expr::col(("e", "oid")).equals(("d", "refobjid")),
        )
        .and_where(
            Expr::col(("d", "classid")).eq(Expr::val("pg_catalog.pg_proc").cast_as("regclass")),
        )
        .and_where(
            Expr::col(("d", "refclassid"))
                .eq(Expr::val("pg_catalog.pg_extension").cast_as("regclass")),
        )
        .and_where(Expr::col(("d", "objid")).equals(("p", "oid")))
        .and_where(Expr::col(("d", "deptype")).eq("e"))
        .take();
    let types = Query::select()
        .distinct()
        .expr_as(Expr::col(("t", "oid")).cast_as("text"), "oid")
        .expr_as(Expr::col(("tn", "nspname")), "schema")
        .expr_as(Expr::col(("t", "typname")), "name")
        .from_as(("pg_catalog", "pg_type"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "tn",
            Expr::col(("tn", "oid")).equals(("t", "typnamespace")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_proc"),
            "p",
            Expr::col(("t", "oid")).eq(PgFunc::any(Expr::col(("p", "proargtypes")))),
        )
        .and_where(Expr::exists(member.clone()))
        .take();
    let rows = Query::select()
        .expr_as(Expr::col(("p", "oid")).cast_as("text"), "oid")
        .expr_as(Expr::col(("n", "nspname")), "schema")
        .expr_as(Expr::col(("p", "proname")), "name")
        .expr_as(Expr::col(("p", "prokind")), "kind")
        .expr_as(
            Func::cust("pg_catalog.pg_get_function_identity_arguments")
                .arg(Expr::col(("p", "oid"))),
            "args",
        )
        .expr_as(Expr::col(("p", "proargtypes")).cast_as("text"), "arg_oids")
        .from_as(("pg_catalog", "pg_proc"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("p", "pronamespace")),
        )
        .and_where(Expr::exists(member))
        .take();
    let mut sql = String::new();
    for records in [types, rows] {
        let projection = Query::select()
            .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("target")))
            .from_subquery(records, "target")
            .order_by(("target", "oid"), Order::Asc)
            .to_string(PostgresQueryBuilder);
        sql.push_str(&projection);
        sql.push_str(";\n");
    }
    sql
}
