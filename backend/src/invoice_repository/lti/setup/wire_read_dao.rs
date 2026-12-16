//! Placement configuration writes retain the caller's transaction and version checks.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Condition, Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn save_update(
    db: &mut PgConnection,
    title: &str,
    login: String,
    redirect: String,
    target: String,
    active: bool,
    expected: i32,
    next: i32,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "placement_save"))
            .values([
                ("title", Expr::val(title.to_owned())),
                ("login_uri", Expr::val(login)),
                ("redirect_uri", Expr::val(redirect)),
                ("target_uri", Expr::val(target)),
                ("active", Expr::val(active)),
                ("version", Expr::val(next)),
            ])
            .and_where(Expr::col("version").eq(expected))
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn save_insert(
    db: &mut PgConnection,
    reg: &str,
    run: &str,
    title: &str,
    client: String,
    login: String,
    redirect: String,
    target: String,
    active: bool,
) -> Result<i32, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "placement_save"))
            .columns([
                "id",
                "run_id",
                "title",
                "client_id",
                "login_uri",
                "redirect_uri",
                "target_uri",
                "active",
            ])
            .values([
                uuid(reg),
                uuid(run),
                Expr::val(title.to_owned()),
                Expr::val(client),
                Expr::val(login),
                Expr::val(redirect),
                Expr::val(target),
                Expr::val(active),
            ])
            .expect("eight placement columns and values")
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn advantage(
    db: &mut PgConnection,
    key: Option<String>,
    nrps: bool,
    next: i32,
    expected: i32,
) -> Result<Option<i32>, sqlx::Error> {
    let mut query = Query::update();
    query
        .table(("private", "placement_configure"))
        .value(
            "tool_public_key",
            Expr::val(key.clone()).cast_as("text").cast_as("jsonb"),
        )
        .value("nrps_enabled", nrps)
        .value("version", next)
        .and_where(Expr::col("version").eq(expected))
        .returning_col("version");
    if key.is_none() {
        query.value("ags_enabled", Expr::Constant(false.into()));
    }
    let (sql, args) = statement(&query);
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn ags(
    db: &mut PgConnection,
    enabled: bool,
    expected: i32,
    next: i32,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "placement_configure"))
            .value("ags_enabled", enabled)
            .value("version", next)
            .and_where(Expr::col("version").eq(expected))
            .cond_where(
                Condition::any()
                    .add(Expr::val(enabled).not())
                    .add(Expr::col("tool_public_key").is_not_null()),
            )
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn selector(
    db: &mut PgConnection,
    uri: Option<String>,
    expected: i32,
    next: i32,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "placement_configure"))
            .value("deep_link_uri", Expr::val(uri.clone()))
            .value("version", next)
            .and_where(Expr::col("version").eq(expected))
            .cond_where(
                Condition::any()
                    .add(Expr::val(uri).cast_as("text").is_null())
                    .add(Expr::col("tool_public_key").is_not_null()),
            )
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
