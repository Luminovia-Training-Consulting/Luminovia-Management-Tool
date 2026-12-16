//! PostgreSQL 17 role evidence. OIDs are join keys only. Keep role names,
//! settings and membership details out of diagnostics and result keys.
use super::{MAX_ITEMS, Result, Tables, digest};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use sqlx::{PgConnection, Row, ValueRef};

const ROLES: (&str, &str) = ("pg_catalog", "pg_roles");

fn attributes() -> SelectStatement {
    Query::select()
        .columns([
            "rolname",
            "rolsuper",
            "rolinherit",
            "rolcreaterole",
            "rolcreatedb",
            "rolcanlogin",
            "rolreplication",
            "rolconnlimit",
            "rolvaliduntil",
            "rolbypassrls",
        ])
        .from(ROLES)
        .take()
}

fn memberships() -> SelectStatement {
    let mut q = Query::select();
    q.from_as(("pg_catalog", "pg_auth_members"), "m");
    for (column, alias) in [
        ("roleid", "granted"),
        ("member", "recipient"),
        ("grantor", "issuer"),
    ] {
        q.column((alias, "rolname")).join_as(
            JoinType::LeftJoin,
            ROLES,
            alias,
            Expr::col((alias, "oid")).equals(("m", column)),
        );
    }
    q.columns(["admin_option", "inherit_option", "set_option"]);
    q
}

fn settings(global: bool) -> SelectStatement {
    // Separate database-independent settings from the selected database.
    // The snapshots can have different database names. A null name denotes ALL.
    let mut q = Query::select();
    q.column(("r", "rolname"))
        .column("setconfig")
        .expr(Expr::col("setrole").eq(Expr::val(0).cast_as("oid")))
        .from(("pg_catalog", "pg_db_role_setting"))
        .join_as(
            JoinType::LeftJoin,
            ROLES,
            "r",
            Expr::col(("r", "oid")).equals("setrole"),
        );
    if global {
        q.and_where(Expr::col("setdatabase").eq(Expr::val(0).cast_as("oid")));
    } else {
        q.inner_join(
            ("pg_catalog", "pg_database"),
            Expr::col(("pg_database", "oid")).equals("setdatabase"),
        )
        .and_where(Expr::col("datname").eq(Func::cust("pg_catalog.current_database")));
    }
    q
}

pub(super) async fn scan(conn: &mut PgConnection) -> Result<Tables> {
    let mut tables = Tables::new();
    let mut count = 0;
    for (category, query) in [
        ("attributes", attributes()),
        ("memberships", memberships()),
        ("global_settings", settings(true)),
        ("database_settings", settings(false)),
    ] {
        let (sql, args) = statement(&query);
        let mut rows = sqlx::query_with(sql, args).fetch(&mut *conn);
        let mut values = Vec::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            count += 1;
            if count > MAX_ITEMS {
                return Err("too many role records".into());
            }
            let row = row?;
            let mut fields = Vec::with_capacity(row.len());
            for index in 0..row.len() {
                let value = row.try_get_raw(index)?;
                fields.push(if value.is_null() {
                    None
                } else {
                    Some(value.as_bytes().map_err(|_| "invalid role field")?)
                });
            }
            if (category == "memberships" && fields[..3].contains(&None))
                || (category.ends_with("_settings")
                    && fields[0].is_none() != row.try_get::<bool, _>(2)?)
            {
                return Err("unresolved role".into());
            }
            values.push(digest(&fields));
        }
        if category == "attributes" && values.is_empty() {
            return Err("incomplete role inventory".into());
        }
        values.sort_unstable();
        tables.insert(("@roles".to_owned(), category.to_owned()), values);
    }
    Ok(tables)
}

#[test]
fn no_password_or_unstable_identifiers_in_role_comparison() {
    let attributes = statement(&attributes()).0.0;
    assert!(!attributes.contains("rolpassword"));
    assert!(!attributes.contains("oid"));
    let grants = statement(&memberships()).0.0;
    assert_eq!(grants.matches("rolname").count(), 3);
    for option in ["admin_option", "inherit_option", "set_option"] {
        assert!(grants.contains(option));
    }
    for global in [true, false] {
        let sql = statement(&settings(global)).0.0;
        assert_eq!(sql.contains("pg_catalog.current_database"), !global);
        assert!(sql.contains("setconfig"));
    }
}
