//! Request markers live on the caller's PostgreSQL transaction only.
//! Keys and values are parameters, never SQL identifiers or fragments.
use super::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) struct Marker(Expr, Expr);

impl Marker {
    pub(super) fn text(key: &'static str, value: impl AsRef<str>) -> Self {
        Self(Expr::val(key), Expr::val(value.as_ref().to_owned()))
    }
    pub(super) fn identifier(key: &'static str, value: impl AsRef<str>) -> Self {
        Self(Expr::val(key), uuid(value.as_ref()).cast_as("text"))
    }
}
fn projection(markers: impl IntoIterator<Item = Marker>) -> SelectStatement {
    let mut query = Query::select();
    extend(&mut query, markers);
    query
}
fn extend(query: &mut SelectStatement, markers: impl IntoIterator<Item = Marker>) {
    for Marker(key, value) in markers {
        query.expr(
            Func::cust("pg_catalog.set_config")
                .arg(key)
                .arg(value)
                .arg(true),
        );
    }
}

pub(super) async fn apply(
    db: &mut PgConnection,
    markers: impl IntoIterator<Item = Marker>,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&projection(markers));
    sqlx::query_with(sql, args).execute(db).await
}

/// Use a transaction-local UTC setting for stable timestamp text projections.
pub(super) async fn utc(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    apply(db, [Marker::text("TimeZone", "UTC")]).await?;
    Ok(())
}

pub(super) async fn named(
    db: &mut PgConnection,
    key: &str,
    value: &str,
) -> Result<(), sqlx::Error> {
    // Older call sites compose a suffix. Restrict the namespace even when
    // a future caller passes an identifier from outside this crate.
    if key != "request.path"
        && !key.strip_prefix("luminovia.").is_some_and(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        })
    {
        return Err(sqlx::Error::Protocol("invalid transaction marker".into()));
    }
    apply(
        db,
        [Marker(
            Expr::val(key.to_owned()),
            Expr::val(value.to_owned()),
        )],
    )
    .await?;
    Ok(())
}

pub(super) async fn worker(
    db: &mut PgConnection,
    markers: impl IntoIterator<Item = Marker>,
) -> Result<Option<()>, sqlx::Error> {
    // Check both the effective identity and explicitly selected role.
    let mut q = projection(markers);
    let (sql, args) = statement(
        q.and_where(
            Expr::from(Func::cust("pg_catalog.current_user"))
                .cast_as("text")
                .eq("service_role"),
        )
        .and_where(
            Expr::from(Func::cust("current_setting").arg("role").arg(true)).eq("service_role"),
        ),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|_| ()))
}

impl Marker {
    pub(super) fn actor(key: &'static str, user: Option<&str>) -> Self {
        let user = user.map_or_else(
            || crate::invoice_repository::builder::auth_uid().cast_as("text"),
            |v| Expr::val(v.to_owned()),
        );
        Self(Expr::val(key), user)
    }
}

/// Require a literal suffix for fixed settings. The caller chooses whether
/// the value must pass through PostgreSQL's canonical UUID representation.
macro_rules! local_context {
    ($db:expr, $($name:literal => $(@$method:ident :)? $value:expr),+ $(,)?) => {{
        use $crate::invoice_repository::context_dao::Marker;
        let settings=[$(local_context!(@field Marker, $name, $($method :)? $value)),+];
        $crate::invoice_repository::context_dao::apply($db,settings)
    }};
    (@field $ty:ident, $name:literal, fixed: $value:expr) => {
        $ty::text($name,$value)
    };
    (@field $ty:ident, $name:literal, actor: $value:expr) => {
        $ty::actor(concat!("luminovia.", $name),$value)
    };
    (@field $ty:ident, $name:literal, identifier: $value:expr) => {
        $ty::identifier(concat!("luminovia.", $name),$value)
    };
    (@field $ty:ident, $name:literal, $value:expr) => {
        $ty::text(concat!("luminovia.", $name),$value)
    };
}

macro_rules! worker_context {
    ($db:expr, $($name:literal => $(@$method:ident :)? $value:expr),+ $(,)?) => {{
        use $crate::invoice_repository::context_dao::Marker;
        let settings=[$(local_context!(@field Marker, $name, $($method :)? $value)),+];
        $crate::invoice_repository::context_dao::worker($db,settings)
    }};
}

/// Transaction locks must share their exact key space with other installations.
/// PostgreSQL supplies the authenticated identity and the lock hash. No lock
/// survives a commit or rollback.
pub(super) struct Lock(Expr);
impl Lock {
    fn hashed(key: Expr) -> Self {
        Self(
            Func::cust("pg_catalog.hashtextextended")
                .arg(key)
                .arg(0_i64)
                .into(),
        )
    }
    pub(super) fn key(value: impl AsRef<str>) -> Self {
        Self::hashed(Expr::val(value.as_ref().to_owned()))
    }
    pub(super) fn number(value: i64) -> Self {
        Self(Expr::val(value))
    }
    pub(super) fn identifier(prefix: &'static str, value: impl AsRef<str>) -> Self {
        use sea_query::extension::postgres::PgExpr;
        Self::hashed(Expr::val(prefix).concatenate(uuid(value.as_ref()).cast_as("text")))
    }
    pub(super) fn actor(prefix: impl AsRef<str>, suffix: impl AsRef<str>) -> Self {
        use sea_query::extension::postgres::PgExpr;
        let actor = crate::invoice_repository::builder::auth_uid().cast_as("text");
        Self::hashed(
            Expr::val(prefix.as_ref().to_owned())
                .concatenate(actor)
                .concatenate(suffix.as_ref().to_owned()),
        )
    }
    pub(super) async fn acquire(self, db: &mut PgConnection) -> Result<PgQueryResult, sqlx::Error> {
        self.with(db, []).await
    }
    pub(super) async fn with(
        self,
        db: &mut PgConnection,
        markers: impl IntoIterator<Item = Marker>,
    ) -> Result<PgQueryResult, sqlx::Error> {
        let mut query = Query::select();
        query.expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(self.0));
        extend(&mut query, markers);
        let (sql, args) = statement(&query);
        sqlx::query_with(sql, args).execute(db).await
    }
}

impl Lock {
    pub(super) async fn shared(self, db: &mut PgConnection) -> Result<(), sqlx::Error> {
        let (sql, args) = statement(
            Query::select().expr(Func::cust("pg_catalog.pg_advisory_xact_lock_shared").arg(self.0)),
        );
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}

pub(super) async fn claims(db: &mut PgConnection) -> Result<(String, Option<String>), sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Func::cust("current_setting").arg("request.jwt.claims"))
            .expr(
                Func::cust("current_setting")
                    .arg("request.jwt.claim.sub")
                    .arg(true),
            ),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

pub(super) async fn billing_event(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let mut q = projection([Marker::text("luminovia.billing_event", "rust-v1")]);
    let (sql, args) = statement(
        q.from(("private", "analytics_actor"))
            .and_where(Expr::col("finance")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn course_share(
    db: &mut PgConnection,
    version: &str,
    run: &str,
) -> Result<bool, sqlx::Error> {
    let mut q = projection([Marker::text("luminovia.course_share_checked", "rust-v1")]);
    let (sql, args) = statement(
        q.from(("private", "course_share_source"))
            .and_where(Expr::col("version_id").eq(uuid(version)))
            .and_where(Expr::col("run_id").eq(uuid(run))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn anonymous(db: &mut PgConnection, marker: Marker) -> Result<bool, sqlx::Error> {
    let mut q = projection([marker]);
    let (sql, args) = statement(
        q.and_where(
            Expr::from(Func::cust("pg_catalog.current_user"))
                .cast_as("text")
                .eq("authenticated"),
        )
        .and_where(crate::invoice_repository::builder::auth_uid().is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

impl Lock {
    pub(super) fn column(prefix: &'static str, field: &'static str) -> Expr {
        use sea_query::extension::postgres::PgExpr;
        let key = Expr::val(prefix).concatenate(Expr::col(field).cast_as("text"));
        Func::cust("pg_catalog.pg_advisory_xact_lock")
            .arg(Self::hashed(key).0)
            .into()
    }
}
pub(super) async fn plan(
    db: &mut PgConnection,
    key: &str,
    dest: &str,
) -> Result<bool, sqlx::Error> {
    use sea_query::extension::postgres::PgExpr;
    let name = Expr::val("course-json:")
        .concatenate(Expr::col("actor").cast_as("text"))
        .concatenate(format!(":{key}"));
    let mut q = Query::select();
    q.expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(Lock::hashed(name).0));
    extend(
        &mut q,
        [
            Marker::text("luminovia.plan_key", key),
            Marker::text("luminovia.plan_company", dest),
            Marker::text("luminovia.plan_run", ""),
            Marker::text("luminovia.plan_job", ""),
        ],
    );
    let (sql, args) = statement(
        q.from(("private", "plan_cat_actor"))
            .and_where(Expr::col("management"))
            .and_where(Expr::col("courses")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn enter(
    db: &mut PgConnection,
    path: &str,
) -> Result<(String, String), sqlx::Error> {
    use sea_query::{CommonTableExpression, WithQuery};
    let prior = Query::select()
        .expr_as(
            crate::invoice_repository::builder::auth_uid().cast_as("text"),
            "actor",
        )
        .expr_as(Func::cust("current_setting").arg("request.path"), "path")
        .take();
    let mut caller = CommonTableExpression::new();
    caller.table_name("caller").materialized(true).query(prior);
    let mut q = Query::select();
    q.columns(["actor", "path"]).from("caller");
    extend(&mut q, [Marker::text("request.path", path)]);
    let (sql, args) = statement(WithQuery::new().cte(caller).query(q));
    let (actor, parent, _): (String, String, String) =
        sqlx::query_as_with(sql, args).fetch_one(db).await?;
    Ok((actor, parent))
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires isolated PostgreSQL fixture"]
async fn context_lock_scope() {
    use sqlx::{Connection, postgres::PgConnectOptions};
    let options = PgConnectOptions::new()
        .socket(std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET").unwrap())
        .database("lum_saved_dao");
    let mut conn = PgConnection::connect_with(&options).await.unwrap();
    let mut peer = PgConnection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    super::session_dao::request(&mut tx, "{}", "/rpc/original")
        .await
        .unwrap();
    let (actor, parent) = enter(&mut tx, "/rpc/nested").await.unwrap();
    assert_eq!(parent, "/rpc/original");
    assert!(named(&mut tx, "role", "service_role").await.is_err());
    assert!(
        worker(&mut tx, [Marker::text("luminovia.test_marker", "bad")])
            .await
            .unwrap()
            .is_none()
    );
    local_context!(&mut *tx,"test_marker"=>@identifier:actor.to_uppercase())
        .await
        .unwrap();
    async fn marker(db: &mut PgConnection, key: &str) -> Option<String> {
        let (sql, args) =
            statement(Query::select().expr(Func::cust("current_setting").arg(key).arg(true)));
        sqlx::query_scalar_with(sql, args)
            .fetch_one(db)
            .await
            .unwrap()
    }
    assert_eq!(
        marker(&mut tx, "luminovia.test_marker").await.as_deref(),
        Some(actor.as_str())
    );
    let original_jit = marker(&mut tx, "jit").await;
    Lock::actor("job-request:", ":suffix")
        .with(&mut tx, [Marker::text("jit", "off")])
        .await
        .unwrap();
    assert_eq!(marker(&mut tx, "jit").await.as_deref(), Some("off"));
    async fn try_lock(db: &mut PgConnection, actor: &str) -> bool {
        let (sql, args) = statement(
            Query::select().expr(
                Func::cust("pg_catalog.pg_try_advisory_xact_lock").arg(
                    Func::cust("pg_catalog.hashtextextended")
                        .arg(format!("job-request:{actor}:suffix"))
                        .arg(0_i64),
                ),
            ),
        );
        sqlx::query_scalar_with(sql, args)
            .fetch_one(db)
            .await
            .unwrap()
    }
    assert!(!try_lock(&mut peer, &actor).await);
    tx.rollback().await.unwrap();
    assert_eq!(marker(&mut conn, "jit").await, original_jit);
    assert!(try_lock(&mut peer, &actor).await);
    assert!(
        marker(&mut conn, "luminovia.test_marker")
            .await
            .unwrap_or_default()
            .is_empty()
    );
}
