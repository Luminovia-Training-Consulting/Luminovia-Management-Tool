//! Namespace, relation and extension facts from the caller's catalogue snapshot.
use super::{Result, SCHEMAS, entry, in_scope};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;

type Members = BTreeMap<i64, String>;

// A relation and a routine can have the same object OID. Keep membership
// separate by owning catalogue and ignore sub-object dependencies.
async fn extension_members(conn: &mut PgConnection) -> Result<(Members, Members)> {
    let extensions = Expr::val("pg_catalog.pg_extension")
        .cast_as("text")
        .cast_as("regclass");
    let (sql, args) = statement(
        Query::select()
            .column("relname")
            .expr(Expr::col("objid").cast_as("bigint"))
            .column("extname")
            .from(("pg_catalog", "pg_depend"))
            .inner_join(
                ("pg_catalog", "pg_extension"),
                Expr::col(("pg_extension", "oid")).equals(("pg_depend", "refobjid")),
            )
            .inner_join(
                ("pg_catalog", "pg_class"),
                Expr::col(("pg_class", "oid")).equals(("pg_depend", "classid")),
            )
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .and_where(Expr::col("refclassid").eq(extensions))
            .and_where(Expr::col("deptype").cast_as("text").eq("e"))
            .and_where(Expr::col("objsubid").eq(0))
            .and_where(Expr::col("nspname").eq("pg_catalog"))
            .and_where(Expr::col("relname").is_in(["pg_class", "pg_proc"])),
    );
    let (mut relations, mut routines) = (Members::new(), Members::new());
    for (catalogue, oid, extension) in sqlx::query_as_with::<_, (String, i64, String), _>(sql, args)
        .fetch_all(conn)
        .await?
    {
        let map = match catalogue.as_str() {
            "pg_class" => &mut relations,
            "pg_proc" => &mut routines,
            _ => return Err("unexpected extension catalogue".into()),
        };
        if map.insert(oid, extension).is_some() {
            return Err("duplicate extension membership".into());
        }
    }
    Ok((relations, routines))
}

type Relation = (
    i64,
    String,
    String,
    String,
    String,
    String,
    Option<Vec<String>>,
    bool,
    bool,
    Option<String>,
);

pub(super) async fn load(conn: &mut PgConnection) -> Result<(Vec<Value>, Members)> {
    let (relations, routines) = extension_members(conn).await?;
    let owner =
        |column: &'static str| Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col(column));
    let (sql, args) = statement(
        Query::select()
            .column("nspname")
            .expr(owner("nspowner"))
            .from(("pg_catalog", "pg_namespace"))
            .and_where(Expr::col("nspname").is_in(SCHEMAS)),
    );
    let mut records = Vec::new();
    for (schema, role) in sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_all(&mut *conn)
        .await?
    {
        records.push(entry("schema", &schema, &schema, "", json!({"owner":role})));
    }
    let kind = Expr::col("relkind").cast_as("text");
    let oid = Expr::col(("pg_class", "oid"));
    let (sql, args) = statement(
        Query::select()
            .expr(oid.clone().cast_as("bigint"))
            .columns(["nspname", "relname"])
            .expr(kind.clone())
            .expr(owner("relowner"))
            .expr(Expr::col("relpersistence").cast_as("text"))
            .columns(["reloptions", "relrowsecurity", "relforcerowsecurity"])
            .expr(
                Expr::case(
                    kind.is_in(["v", "m"]),
                    Func::cust("pg_catalog.pg_get_viewdef").arg(oid),
                )
                .finally(Option::<String>::None),
            )
            .from(("pg_catalog", "pg_class"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .and_where(Expr::col("nspname").is_in(SCHEMAS.into_iter().chain(["auth", "storage"]))),
    );
    for (oid, schema, name, kind, role, persistence, options, enabled, forced, definition) in
        sqlx::query_as_with::<_, Relation, _>(sql, args)
            .fetch_all(conn)
            .await?
    {
        if in_scope(&schema, &name, &kind) {
            records.push(entry(
                "relation",
                &schema,
                &name,
                "",
                json!({
                    "relkind":kind,
                    "owner":role,
                    "extension":relations.get(&oid),
                    "in_app_schema":SCHEMAS.contains(&schema.as_str()),
                    "persistence":persistence,
                    "options":options,
                    "rls_enabled":enabled,
                    "rls_forced":forced,
                    "view_definition":definition,
                }),
            ));
        }
    }
    Ok((records, routines))
}
