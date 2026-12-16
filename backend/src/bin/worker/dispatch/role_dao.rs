//! Inspect only the current login. Service workers need permission to SET
//! service_role. Identity and webhook logins must not have it.
use luminovia_backend::invoice_repository::builder::statement;
use luminovia_backend::transaction_dao::Profile as TxProfile;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::PgConnection;
fn role_query(service: bool) -> SelectStatement {
    let login = Expr::from(Func::cust("pg_catalog.session_user"));
    let invalid = Query::select()
        .column("roleid")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("roleid")
                .equals(("r", "oid"))
                .or(Expr::col("member").equals(("r", "oid")).and(
                    Expr::col("roleid")
                        .ne(Expr::val("service_role").cast_as("text").cast_as("regrole"))
                        .or(Expr::col("admin_option"))
                        .or(Expr::col("inherit_option")),
                )),
        )
        .take();
    let grant = Func::cust("pg_catalog.pg_has_role")
        .arg(Expr::col(("r", "oid")))
        .arg(Expr::val("service_role").cast_as("name"))
        .arg("SET");
    let mut query = Query::select();
    query
        .expr(Expr::from(grant).eq(service))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(login.clone()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(login))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::col("rolname").cast_as("text").is_not_in([
            "authenticated",
            "service_role",
            "authenticator",
            "anon",
            "supabase_admin",
        ]))
        .and_where(Expr::exists(invalid).not());
    for flag in [
        "rolsuper",
        "rolinherit",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
    ] {
        query.and_where(Expr::col(flag).not());
    }
    query
}
pub(super) async fn valid(db: &mut PgConnection, service: bool) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&role_query(service));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .unwrap_or(false))
}
#[test]
fn login_guard_has_fixed_privilege_checks() {
    let (sql, _) = statement(&role_query(true));
    assert_eq!(sql.0, statement(&role_query(false)).0.0);
    for field in [
        "rolcanlogin",
        "rolsuper",
        "rolinherit",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
        "pg_has_role",
        "admin_option",
        "inherit_option",
        "roleid",
        "member",
    ] {
        assert!(sql.0.contains(field));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Profile {
    Identity,
    Webhook,
    Service,
}
impl Profile {
    fn for_family(family: &str) -> Option<Self> {
        match family {
            "identity" => Some(Self::Identity),
            "webhook" => Some(Self::Webhook),
            "entry" | "integration" | "launch" | "files" | "mail" => Some(Self::Service),
            _ => None,
        }
    }
    fn isolation(self) -> TxProfile {
        match self {
            Self::Identity => TxProfile::Serializable,
            Self::Webhook | Self::Service => TxProfile::Fresh,
        }
    }
    fn settings(self) -> SelectStatement {
        let mut q = Query::select();
        let mut add = |name: &'static str, value: &'static str| {
            q.expr(
                Func::cust("pg_catalog.set_config")
                    .arg(name)
                    .arg(value)
                    .arg(true),
            );
        };
        if self == Self::Service {
            add("role", "service_role");
        }
        for (name, value) in [
            ("statement_timeout", "5s"),
            ("lock_timeout", "2s"),
            ("DateStyle", "ISO, YMD"),
            ("TimeZone", "UTC"),
            ("search_path", "pg_catalog"),
        ] {
            add(name, value);
        }
        q
    }
}
pub(super) async fn begin(
    pool: &sqlx::PgPool,
    family: &str,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, &'static str> {
    let mode = Profile::for_family(family).ok_or(super::ACCESS)?;
    let mut tx = mode
        .isolation()
        .pool(pool)
        .await
        .map_err(|_| super::STORAGE)?;
    let (sql, args) = statement(&mode.settings());
    sqlx::query_with(sql, args)
        .execute(&mut *tx)
        .await
        .map_err(|_| super::STORAGE)?;
    Ok(tx)
}
#[test]
fn transaction_profile_is_closed_and_service_only() {
    for family in [
        "identity",
        "webhook",
        "entry",
        "integration",
        "launch",
        "files",
        "mail",
    ] {
        let mode = Profile::for_family(family).unwrap();
        let expected = if family == "identity" {
            TxProfile::Serializable
        } else {
            TxProfile::Fresh
        };
        assert_eq!(mode.isolation(), expected);
        let (sql, _) = statement(&mode.settings());
        let service = !matches!(family, "identity" | "webhook");
        assert_eq!(
            sql.0.matches("set_config").count(),
            if service { 6 } else { 5 }
        );
        assert!(!sql.0.contains("service_role"));
    }
    assert!(Profile::for_family("other").is_none());
}
