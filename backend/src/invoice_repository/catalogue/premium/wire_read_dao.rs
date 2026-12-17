//! Bound catalogue premium settings locks and request history writes.
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn create_settings_statement(key: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "catalogue_lms_settings"))
        .columns(["organisation_id"])
        .values_panic([uuid(key)])
        .returning_col("organisation_id")
        .take();
    business_write(
        write,
        business(
            "company_premium_settings",
            "created",
            Expr::col(("c", "organisation_id")),
        ),
        None,
    )
}

pub(super) async fn create_settings(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&create_settings_statement(key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn premium_create_hooks() -> &'static [Hook] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(create_settings_statement("")));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> = LazyLock::new(|| {
        [(
            "private.company_premium_settings",
            "organisation_id",
            "all",
            &*QUERIES,
        )]
    });
    &*HOOKS
}

/// Lock the same settings row for both the initial probe and the post-insert read.
pub(super) async fn settings(
    db: &mut PgConnection,
) -> Result<Option<(bool, bool, i32, Option<i32>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["enabled", "activation", "version", "webhook_access_epoch"])
            .from(("private", "catalogue_lms_settings"))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

/// Arguments for recording a premium settings event.
pub(super) struct EventArgs<'a> {
    pub(super) key: &'a str,
    pub(super) req: &'a str,
    pub(super) old: bool,
    pub(super) enabled: bool,
    pub(super) prior: i32,
    pub(super) version: i32,
    pub(super) status: &'a str,
}

/// Record the previous state and request outcome before the business audit.
pub(super) async fn event(db: &mut PgConnection, event: EventArgs<'_>) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "catalogue_org_events"))
            .columns([
                "actor_id",
                "organisation_id",
                "request_id",
                "previous_enabled",
                "requested_enabled",
                "previous_version",
                "expected_version",
                "result",
            ])
            .values_panic([
                Expr::from(Func::cust("auth.uid")),
                uuid(event.key),
                uuid(event.req),
                Expr::val(event.old),
                Expr::val(event.enabled),
                Expr::val(event.prior),
                Expr::val(event.version),
                Expr::val(event.status),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Setting {
    Activation,
    Delegation,
    Entitlement,
}
fn update_settings_statement(
    setting: Setting,
    enabled: bool,
    next: i32,
    at: String,
    version: i32,
    epoch: i32,
) -> WithQuery {
    let (view, column) = match setting {
        Setting::Activation => ("catalogue_lms_settings", "activation"),
        Setting::Delegation => ("catalogue_lms_entitled", "self_service"),
        Setting::Entitlement => ("catalogue_lms_entitled", "enabled"),
    };
    let write = Query::update()
        .table(("private", view))
        .value(column, enabled)
        .value("version", next)
        .value("updated_by", Func::cust("auth.uid"))
        .value(
            "updated_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .value("webhook_access_epoch", epoch)
        .and_where(Expr::col("version").eq(version))
        .returning_col("organisation_id")
        .take();
    business_write(
        write,
        business(
            "company_premium_settings",
            "updated",
            Expr::col(("c", "organisation_id")),
        ),
        None,
    )
}

pub(super) async fn update_settings(
    db: &mut PgConnection,
    setting: Setting,
    enabled: bool,
    next: i32,
    at: String,
    version: i32,
    epoch: i32,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&update_settings_statement(
        setting, enabled, next, at, version, epoch,
    ));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub fn premium_settings_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            Setting::Activation,
            Setting::Delegation,
            Setting::Entitlement,
        ]
        .map(|setting| {
            wire(update_settings_statement(
                setting,
                false,
                0,
                String::new(),
                0,
                0,
            ))
        })
    });
    static QUERIES: LazyLock<[&str; 3]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 1]> = LazyLock::new(|| {
        [(
            "private.company_premium_settings",
            "organisation_id",
            "all",
            &*QUERIES,
        )]
    });
    &*HOOKS
}

#[test]
fn premium_changes_use_distinct_permitted_fields() {
    let commands = premium_settings_hooks()[0].3;
    for (index, setting) in [
        Setting::Activation,
        Setting::Delegation,
        Setting::Entitlement,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            commands[index],
            wire(update_settings_statement(
                setting,
                true,
                12,
                "instant".into(),
                11,
                9
            ))
        );
    }
    assert!(commands[1].contains("self_service"));
    assert!(!commands[2].contains("self_service"));
}
