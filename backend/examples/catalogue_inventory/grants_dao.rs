//! Catalogue ACLs, including explicit empty arrays and global default grants.
//! PostgreSQL decodes native aclitem values. Rust scopes objects, resolves
//! the special PUBLIC grantee and orders the individual privileges.
use super::{Result, SCHEMAS, entry, in_scope};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, IntoIden, Query, SelectStatement, TableRef};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Object {
    Schema,
    Relation,
    Routine,
    Column,
    Future,
}
impl Object {
    fn kind(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Relation => "relation",
            Self::Routine => "routine",
            Self::Column => "column",
            Self::Future => "future_default",
        }
    }

    fn query(self) -> SelectStatement {
        let mut q = Query::select();
        let empty = || Expr::Constant("".into());
        let schema = || Expr::col("nspname");
        let (name, detail, relation_kind, acl, defaults) = match self {
            Self::Schema => {
                q.from(("pg_catalog", "pg_namespace"));
                (
                    schema(),
                    empty(),
                    empty(),
                    "nspacl",
                    Some(default_acl("n", "nspowner")),
                )
            }
            Self::Routine => {
                q.from(("pg_catalog", "pg_proc")).inner_join(
                    ("pg_catalog", "pg_namespace"),
                    Expr::col("pronamespace").equals(("pg_namespace", "oid")),
                );
                let identity = Func::cust("pg_catalog.pg_get_function_identity_arguments")
                    .arg(Expr::col(("pg_proc", "oid")));
                (
                    Expr::col("proname"),
                    identity.into(),
                    empty(),
                    "proacl",
                    Some(default_acl("f", "proowner")),
                )
            }
            Self::Relation | Self::Column => {
                q.from(("pg_catalog", "pg_class")).inner_join(
                    ("pg_catalog", "pg_namespace"),
                    Expr::col("relnamespace").equals(("pg_namespace", "oid")),
                );
                let kind = Expr::col("relkind").cast_as("text");
                let name = Expr::col("relname");
                if matches!(self, Self::Column) {
                    q.inner_join(
                        ("pg_catalog", "pg_attribute"),
                        Expr::col("attrelid").equals(("pg_class", "oid")),
                    )
                    .and_where(Expr::col("attnum").gt(0))
                    .and_where(Expr::col("attisdropped").eq(false))
                    .and_where(Expr::col("attacl").is_not_null());
                    (name, Expr::col("attname"), kind, "attacl", None)
                } else {
                    let default = Expr::case(kind.clone().eq("S"), default_acl("s", "relowner"))
                        .finally(default_acl("r", "relowner"));
                    (name, empty(), kind, "relacl", Some(default.into()))
                }
            }
            Self::Future => {
                q.from(("pg_catalog", "pg_default_acl")).left_join(
                    ("pg_catalog", "pg_namespace"),
                    Expr::col("defaclnamespace").equals(("pg_namespace", "oid")),
                );
                (
                    username(Expr::col("defaclrole")),
                    Expr::col("defaclobjtype").cast_as("text"),
                    empty(),
                    "defaclacl",
                    None,
                )
            }
        };
        q.and_where(match self {
            Self::Relation | Self::Column => {
                schema().is_in(SCHEMAS.into_iter().chain(["auth", "storage"]))
            }
            Self::Future => schema()
                .is_in(SCHEMAS)
                .or(Expr::col("defaclnamespace").cast_as("bigint").eq(0_i64)),
            _ => schema().is_in(SCHEMAS),
        });
        let acl = Expr::col(acl);
        let effective = match defaults {
            Some(default) => Func::coalesce([acl.clone(), default]).into(),
            None => acl.clone(),
        };
        // A table function can reference its left input without explicit
        // LATERAL in PostgreSQL. LEFT JOIN retains objects with zero entries.
        q.left_join(
            TableRef::FunctionCall(
                Func::cust("pg_catalog.aclexplode").arg(effective),
                "g".into_iden(),
            ),
            Expr::Constant(true.into()),
        )
        .expr(schema().cast_as("text"))
        .expr(name.cast_as("text"))
        .expr(detail)
        .expr(relation_kind)
        .expr(acl.is_null())
        .expr(username(Expr::col(("g", "grantor"))))
        .expr(Expr::col(("g", "grantee")).cast_as("bigint"))
        .expr(username(Expr::col(("g", "grantee"))))
        .column(("g", "privilege_type"))
        .column(("g", "is_grantable"));
        q
    }
}

fn default_acl(kind: &'static str, owner: &'static str) -> Expr {
    Func::cust("pg_catalog.acldefault")
        .arg(Expr::Constant(kind.into()))
        .arg(Expr::col(owner))
        .into()
}

fn username(oid: Expr) -> Expr {
    Expr::from(Func::cust("pg_catalog.pg_get_userbyid").arg(oid)).cast_as("text")
}

// Tuple order matches the catalogue export's bytewise grant sort.
type Grant = (String, String, bool, String, bool);
type Key = (String, String, String, bool);

pub(super) async fn load(conn: &mut PgConnection) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    for object in [
        Object::Schema,
        Object::Relation,
        Object::Routine,
        Object::Column,
        Object::Future,
    ] {
        let (sql, args) = statement(&object.query());
        let mut rows = sqlx::query_with(sql, args).fetch(&mut *conn);
        let mut grouped = BTreeMap::<Key, Vec<Grant>>::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            let schema = row.try_get::<Option<&str>, _>(0)?.unwrap_or_default();
            let name: &str = row.try_get(1)?;
            if matches!(object, Object::Relation | Object::Column)
                && !in_scope(schema, name, row.try_get(3)?)
            {
                continue;
            }
            let grants = grouped
                .entry((schema.into(), name.into(), row.try_get(2)?, row.try_get(4)?))
                .or_default();
            if let Some(grantee) = row.try_get::<Option<i64>, _>(6)? {
                let public = grantee == 0;
                let role = if public {
                    "PUBLIC".to_owned()
                } else {
                    row.try_get(7)?
                };
                grants.push((
                    row.try_get(5)?,
                    role,
                    public,
                    row.try_get(8)?,
                    row.try_get(9)?,
                ));
            }
        }
        for ((schema, name, detail, acl_is_null), mut grants) in grouped {
            grants.sort_unstable();
            let entries = grants
                .into_iter()
                .map(|(grantor, grantee, is_public, privilege, grantable)| {
                    json!({
                        "grantor": grantor,
                        "grantee": grantee,
                        "is_public": is_public,
                        "privilege": privilege,
                        "grantable": grantable
                    })
                })
                .collect::<Vec<_>>();
            result.push(entry(
                object.kind(),
                &schema,
                &name,
                &detail,
                json!({"acl_is_null":acl_is_null,"entries":entries}),
            ));
        }
    }
    Ok(result)
}
