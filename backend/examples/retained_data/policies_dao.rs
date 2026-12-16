//! Compare security metadata by name, never by cluster-local OID. Unlike
//! information_schema's privilege views, catalogue ACLs include other roles.
use super::{Fingerprint, Result, Tables, digest};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::PgConnection;

fn array(column: &'static str) -> Expr {
    // Let PostgreSQL decode quoted role names and aclitem grant options.
    Expr::from(Func::cust("pg_catalog.array_to_json").arg(Expr::col(column))).cast_as("text")
}

fn relations() -> SelectStatement {
    Query::select()
        .columns(["nspname", "relname"])
        .from(("pg_catalog", "pg_class"))
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col("relnamespace").equals(("pg_namespace", "oid")),
        )
        .and_where(
            Expr::col("relkind")
                .cast_as("text")
                .is_in(["r", "p", "v", "m", "f", "S"]),
        )
        .take()
}

fn include(schema: &str) -> bool {
    !schema.starts_with("pg_") && schema != "information_schema"
}

// Boundaries and SQL NULL are significant. ACL and role order are not.
// NULL relation ACL means owner defaults, whereas [] explicitly revokes all.
fn fingerprint(fields: &[Option<&str>], array: Option<&str>) -> Result<Fingerprint> {
    let mut values: Vec<String> = match array {
        Some(text) => serde_json::from_str(text)?,
        None => Vec::new(),
    };
    values.sort_unstable();
    let mut parts: Vec<_> = fields.iter().map(|s| s.map(str::as_bytes)).collect();
    parts.push(array.map(|_| b"".as_slice()));
    parts.extend(values.iter().map(|value| Some(value.as_bytes())));
    Ok(digest(&parts))
}

pub(super) async fn scan(conn: &mut PgConnection) -> Result<Tables> {
    let mut tables = Tables::new();
    type Relation = (String, String, String, bool, bool, Option<String>);
    let (sql, args) = statement(
        relations()
            .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("relowner")))
            .columns(["relrowsecurity", "relforcerowsecurity"])
            .expr(array("relacl")),
    );
    for (schema, table, owner, enabled, forced, acl) in
        sqlx::query_as_with::<_, Relation, _>(sql, args)
            .fetch_all(&mut *conn)
            .await?
    {
        if include(&schema) {
            let flags = [
                Some("table"),
                Some(owner.as_str()),
                Some(if enabled { "1" } else { "0" }),
                Some(if forced { "1" } else { "0" }),
            ];
            tables.insert((schema, table), vec![fingerprint(&flags, acl.as_deref())?]);
        }
    }

    type Column = (String, String, String, String);
    let (sql, args) = statement(
        relations()
            .inner_join(
                ("pg_catalog", "pg_attribute"),
                Expr::col("attrelid").equals(("pg_class", "oid")),
            )
            .column("attname")
            .expr(array("attacl"))
            .and_where(Expr::col("attnum").gt(0))
            .and_where(Expr::col("attisdropped").eq(false))
            .and_where(Expr::col("attacl").is_not_null()),
    );
    for (schema, table, name, acl) in sqlx::query_as_with::<_, Column, _>(sql, args)
        .fetch_all(&mut *conn)
        .await?
    {
        if include(&schema) {
            tables.entry((schema, table)).or_default().push(fingerprint(
                &[Some("column"), Some(name.as_str())],
                Some(&acl),
            )?);
        }
    }

    type Policy = (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
    );
    let (sql, args) = statement(
        Query::select()
            .columns([
                "schemaname",
                "tablename",
                "policyname",
                "permissive",
                "cmd",
                "qual",
                "with_check",
            ])
            .expr(array("roles"))
            .from(("pg_catalog", "pg_policies")),
    );
    for (schema, table, name, mode, cmd, using, check, roles) in
        sqlx::query_as_with::<_, Policy, _>(sql, args)
            .fetch_all(conn)
            .await?
    {
        if include(&schema) {
            let fields = [
                Some("policy"),
                Some(name.as_str()),
                Some(mode.as_str()),
                Some(cmd.as_str()),
                using.as_deref(),
                check.as_deref(),
            ];
            tables
                .entry((schema, table))
                .or_default()
                .push(fingerprint(&fields, Some(&roles))?);
        }
    }
    for values in tables.values_mut() {
        values.sort_unstable();
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_acl_order_but_preserves_grant_options_and_nulls() -> Result<()> {
        let column = [Some("column"), Some("a,b")];
        let first = fingerprint(&column, Some(r#"["a=r/owner","b=w*/owner"]"#))?;
        assert_eq!(
            first,
            fingerprint(&column, Some(r#"["b=w*/owner","a=r/owner"]"#))?
        );
        assert_ne!(
            first,
            fingerprint(&column, Some(r#"["b=w/owner","a=r/owner"]"#))?
        );
        assert_ne!(
            fingerprint(&column, None)?,
            fingerprint(&column, Some("[]"))?
        );
        assert_ne!(
            fingerprint(&[None, Some("true")], Some("[]"))?,
            fingerprint(&[Some("true"), None], Some("[]"))?
        );
        Ok(())
    }
}
