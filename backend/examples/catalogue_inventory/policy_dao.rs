//! Policy and trigger metadata within the caller's catalogue snapshot.
use super::{Result, SCHEMAS, entry, in_scope};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

fn relations(table: &'static str, relation: &'static str) -> SelectStatement {
    Query::select()
        .column(("pg_namespace", "nspname"))
        .column("relname")
        .expr(Expr::col("relkind").cast_as("text"))
        .from(("pg_catalog", table))
        .inner_join(
            ("pg_catalog", "pg_class"),
            Expr::col(("pg_class", "oid")).equals((table, relation)),
        )
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
        )
        .and_where(
            Expr::col(("pg_namespace", "nspname"))
                .is_in(SCHEMAS.into_iter().chain(["auth", "storage"])),
        )
        .take()
}

fn roles(mut values: Vec<(String, bool)>) -> Value {
    // Match C collation, distinguishing a named role "PUBLIC" from role zero.
    values.sort_unstable();
    Value::Array(
        values
            .into_iter()
            .map(|(name, is_public)| json!({"name":name,"is_public":is_public}))
            .collect(),
    )
}

async fn policy_roles(conn: &mut PgConnection) -> Result<HashMap<i64, Vec<(String, bool)>>> {
    // Expand once for the snapshot, retaining PostgreSQL's role name resolution.
    let expanded = Query::select()
        .expr_as(Expr::col("oid").cast_as("bigint"), "policy_id")
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::col("polroles")),
            "role_id",
        )
        .from(("pg_catalog", "pg_policy"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("policy_id")
            .expr(Expr::col("role_id").cast_as("bigint"))
            .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("role_id")))
            .from_subquery(expanded, "members"),
    );
    let mut grouped = HashMap::<i64, Vec<(String, bool)>>::new();
    for (policy, id, name) in sqlx::query_as_with::<_, (i64, i64, String), _>(sql, args)
        .fetch_all(conn)
        .await?
    {
        let member = if id == 0 {
            ("PUBLIC".to_owned(), true)
        } else {
            (name, false)
        };
        grouped.entry(policy).or_default().push(member);
    }
    Ok(grouped)
}

pub(super) async fn load(conn: &mut PgConnection) -> Result<Vec<Value>> {
    let mut output = Vec::new();
    let mut members = policy_roles(conn).await?;
    let expression = |field: &'static str| {
        Func::cust("pg_catalog.pg_get_expr")
            .arg(Expr::col(field))
            .arg(Expr::col("polrelid"))
    };
    let (sql, args) = statement(
        relations("pg_policy", "polrelid")
            .column("polname")
            .expr(Expr::col(("pg_policy", "oid")).cast_as("bigint"))
            .expr(Expr::col("polcmd").cast_as("text"))
            .column("polpermissive")
            .expr(expression("polqual"))
            .expr(expression("polwithcheck")),
    );
    for row in sqlx::query_with(sql, args).fetch_all(&mut *conn).await? {
        let schema: &str = row.try_get(0)?;
        let name: &str = row.try_get(1)?;
        let policy: &str = row.try_get(3)?;
        if !in_scope(schema, name, row.try_get(2)?)
            || !(SCHEMAS.contains(&schema)
                || (schema == "storage" && policy.starts_with("portal_")))
        {
            continue;
        }
        let id: i64 = row.try_get(4)?;
        output.push(entry(
            "policy",
            schema,
            name,
            policy,
            json!({
                "command":row.try_get::<&str,_>(5)?,
                "permissive":row.try_get::<bool,_>(6)?,
                "roles":members.remove(&id).map(roles),
                "using":row.try_get::<Option<&str>,_>(7)?,
                "with_check":row.try_get::<Option<&str>,_>(8)?,
            }),
        ));
    }
    let (sql, args) = statement(
        relations("pg_trigger", "tgrelid")
            .inner_join(
                ("pg_catalog", "pg_proc"),
                Expr::col(("pg_proc", "oid")).equals(("pg_trigger", "tgfoid")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "routine_ns",
                Expr::col(("routine_ns", "oid")).equals(("pg_proc", "pronamespace")),
            )
            .column("tgname")
            .expr(Expr::col("tgenabled").cast_as("text"))
            .column("tgisinternal")
            .column(("routine_ns", "nspname"))
            .column("proname")
            .expr(
                Func::cust("pg_catalog.pg_get_function_identity_arguments")
                    .arg(Expr::col(("pg_proc", "oid"))),
            )
            .expr(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("pg_trigger", "oid")))),
    );
    for row in sqlx::query_with(sql, args).fetch_all(conn).await? {
        let schema: &str = row.try_get(0)?;
        let name: &str = row.try_get(1)?;
        let routine_schema: &str = row.try_get(6)?;
        if !in_scope(schema, name, row.try_get(2)?)
            || !(SCHEMAS.contains(&schema) || SCHEMAS.contains(&routine_schema))
        {
            continue;
        }
        output.push(entry(
            "trigger",
            schema,
            name,
            row.try_get(3)?,
            json!({
                "enabled":row.try_get::<&str,_>(4)?,
                "internal":row.try_get::<bool,_>(5)?,
                "function_schema":routine_schema,
                "function_name":row.try_get::<&str,_>(7)?,
                "function_identity_args":row.try_get::<&str,_>(8)?,
                "definition":row.try_get::<&str,_>(9)?,
            }),
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_and_named_roles_have_stable_distinct_entries() {
        assert_eq!(
            roles(vec![
                ("PUBLIC".into(), true),
                ("abc".into(), false),
                ("PUBLIC".into(), false)
            ]),
            json!([
                {"name":"PUBLIC","is_public":false},{"name":"PUBLIC","is_public":true},{"name":"abc","is_public":false}
            ])
        );
    }
}
