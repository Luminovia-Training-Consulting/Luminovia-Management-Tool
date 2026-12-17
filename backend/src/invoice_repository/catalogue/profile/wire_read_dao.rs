use super::Selection;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::PgConnection;

pub(super) async fn selected(
    db: &mut PgConnection,
    scope: Selection,
    topic: &str,
) -> Result<bool, sqlx::Error> {
    let table = match scope {
        Selection::Own => "own_expertise_selected",
        Selection::Managed => "catalogue_topics",
    };
    let (sql, args) = statement(
        Query::select()
            .column("topic_id")
            .from(("private", table))
            .and_where(Expr::col("topic_id").eq(uuid(topic))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn state(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
) -> Result<Option<(i32, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(Expr::col("evidence_id").cast_as("text"), "evidence_id")
            .from(("private", "deselect_state"))
            .and_where(Expr::col("user_id").eq(uuid(key)))
            .and_where(Expr::col("topic_id").eq(uuid(topic)))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn profile_statement(key: &str, name: &str, locale: &str, zone: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::{Func, JoinType};

    let write = Query::update()
        .table(("private", "catalogue_edit_profiles"))
        .value("display_name", Expr::val(name.to_owned()))
        .value("locale", Expr::val(locale.to_owned()))
        .value("time_zone", Expr::val(zone.to_owned()))
        .and_where(Expr::col("id").eq(uuid(key)))
        .returning_all()
        .take();
    let business_fields = |alias: &'static str| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    let mut events = business("profiles", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "catalogue_edit_profiles"),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(business_fields("c").ne(business_fields("previous"))),
        );
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}

pub(super) async fn update_profile(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    locale: &str,
    zone: &str,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&profile_statement(key, name, locale, zone));
    sqlx::query_with(sql, args).execute(db).await
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn profile_activity_hooks() -> &'static [Hook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(|| wire(profile_statement("", "", "", "")));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.profiles", "id", "all", &*COMMANDS)]);
    &*HOOKS
}
