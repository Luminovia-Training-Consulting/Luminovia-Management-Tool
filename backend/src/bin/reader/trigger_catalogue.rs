//! Read-only catalogue queries for trigger installation and inventory.
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Order, Query, SelectStatement};
pub(super) fn signature_hash(source: Expr) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.encode")
            .arg(
                Func::cust("pg_catalog.sha256")
                    .arg(Func::cust("pg_catalog.convert_to").arg(source).arg("UTF8")),
            )
            .arg("hex"),
    )
}

fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
fn object(fields: impl IntoIterator<Item = (&'static str, Expr)>) -> SelectStatement {
    let mut json = Func::cust("pg_catalog.json_build_object");
    for (name, value) in fields {
        json = json.arg(name).arg(value);
    }
    Query::select().expr(json).take()
}
pub(super) fn header(registry: &str) -> SelectStatement {
    let system = Query::select()
        .expr(Expr::col("system_identifier").cast_as("text"))
        .from_function(Func::cust("pg_catalog.pg_control_system"), "control")
        .take();
    let database = Query::select()
        .expr(Expr::col("oid").cast_as("bigint"))
        .from(("pg_catalog", "pg_database"))
        .and_where(Expr::col("datname").eq(Func::cust("pg_catalog.current_database")))
        .take();
    object([
        ("format", Expr::val(1)),
        ("registry", Expr::val(registry)),
        (
            "version",
            Expr::from(Func::cust("pg_catalog.current_setting").arg("server_version_num"))
                .cast_as("integer"),
        ),
        ("system", scalar(system)),
        ("database", scalar(database)),
    ])
}
fn triggers(mut query: SelectStatement) -> SelectStatement {
    query
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_class"),
            "c",
            Expr::col(("c", "oid")).equals(("t", "tgrelid")),
        )
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("c", "relnamespace")),
        )
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("n", "nspname")).is_in(["private", "public", "auth", "storage"]))
        .order_by(("t", "oid"), Order::Asc)
        .take()
}
fn oid() -> Expr {
    Expr::col(("t", "oid")).cast_as("bigint")
}
pub(super) fn identifiers() -> SelectStatement {
    triggers(Query::select().expr(oid()).take())
}
pub(super) fn bindings() -> SelectStatement {
    let function = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("p", "oid")));
    let trigger = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let row = object([
        ("oid", oid()),
        ("schema", Expr::col(("n", "nspname"))),
        ("relation", Expr::col(("c", "relname"))),
        ("name", Expr::col(("t", "tgname"))),
        ("enabled", Expr::col(("t", "tgenabled"))),
        ("conditional", Expr::col(("t", "tgqual")).is_not_null()),
        ("function_schema", Expr::col(("f", "nspname"))),
        ("routine", Expr::col(("p", "proname"))),
        ("language", Expr::col(("l", "lanname"))),
        ("function_sha", signature_hash(function.into())),
        ("trigger_sha", signature_hash(trigger.into())),
    ]);
    triggers(row)
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_proc"),
            "p",
            Expr::col(("p", "oid")).equals(("t", "tgfoid")),
        )
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "f",
            Expr::col(("f", "oid")).equals(("p", "pronamespace")),
        )
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_language"),
            "l",
            Expr::col(("l", "oid")).equals(("p", "prolang")),
        )
        .take()
}
#[test]
fn inventory_enumerates_before_resolving_routines() {
    use sea_query::PostgresQueryBuilder;
    let ids = identifiers().to_string(PostgresQueryBuilder);
    let rows = bindings().to_string(PostgresQueryBuilder);
    assert!(!ids.as_str().contains("pg_proc"));
    assert!(rows.as_str().contains("pg_proc"));
    assert_eq!(
        ids.split_once(" WHERE ").unwrap().1,
        rows.split_once(" WHERE ").unwrap().1
    );
    assert_eq!(rows.matches("pg_catalog.sha256").count(), 2);
}
