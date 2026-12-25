use super::{BTreeMap, GROUPS, Palette};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query, UnionType};
use sqlx::{
    Error, PgConnection,
    postgres::{PgQueryResult, PgRow},
};
fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

// The single version-checked write leaves omitted flags untouched, including
// preferences added after older clients shipped. No preliminary lock read.
pub(super) async fn notifications(
    db: &mut PgConnection,
    payload: &BTreeMap<String, bool>,
    version: i32,
    next: i32,
    at: String,
) -> Result<PgQueryResult, Error> {
    let mut q = Query::update();
    q.table(("private", "personal_write_notifications"));
    for column in GROUPS {
        if let Some(value) = payload.get(column) {
            q.value(column, *value);
        }
    }
    let (s, a) = statement(
        q.value("version", next)
            .value("updated_at", time(at))
            .value(
                "last_refresh_at",
                Expr::Constant(Option::<String>::None.into()),
            )
            .and_where(Expr::col("version").eq(version)),
    );
    sqlx::query_with(s, a).execute(db).await
}
pub(super) async fn colors(
    db: &mut PgConnection,
    p: Palette,
    next: i32,
    at: String,
) -> Result<PgQueryResult, Error> {
    let fields = [
        "personal_event_color",
        "assignment_event_color",
        "customer_event_color",
    ];
    let values = [
        p.p_personal_event_color,
        p.p_assignment_event_color,
        p.p_customer_event_color,
    ];
    let table = ("private", "personal_write_colors");
    let (s, a) = if p.p_expected_version == 0 {
        let mut q = Query::insert();
        q.into_table(table)
            .columns(["user_id", fields[0], fields[1], fields[2], "version"]);
        statement(
            q.values_panic(
                std::iter::once(crate::invoice_repository::builder::auth_uid())
                    .chain(values.into_iter().map(Expr::val))
                    .chain([Expr::val(next)]),
            ),
        )
    } else {
        let mut q = Query::update();
        q.table(table);
        for (field, value) in fields.into_iter().zip(values) {
            q.value(field, value);
        }
        statement(
            q.value("version", next)
                .value("updated_at", time(at))
                .and_where(Expr::col("version").eq(p.p_expected_version)),
        )
    };
    sqlx::query_with(s, a).execute(db).await
}
pub(super) struct Quiet {
    pub enabled: bool,
    pub start: i32,
    pub end: i32,
    pub zone: String,
    pub next: i32,
    pub at: String,
    pub version: i32,
}
pub(super) async fn quiet(db: &mut PgConnection, q: Quiet) -> Result<PgQueryResult, Error> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "personal_write_attention"))
            .value("enabled", q.enabled)
            .value("starts_minute", q.start)
            .value("ends_minute", q.end)
            .value("time_zone", q.zone)
            .value("version", q.next)
            .value("updated_at", time(q.at))
            .and_where(Expr::col("version").eq(q.version)),
    );
    sqlx::query_with(s, a).execute(db).await
}
pub(super) async fn active(db: &mut PgConnection) -> Result<Option<(i32, i32, String)>, Error> {
    let (s, a) = statement(
        Query::select()
            .columns(["starts_minute", "ends_minute", "time_zone"])
            .from(("private", "personal_attention"))
            .and_where(Expr::col("enabled")),
    );
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn calendar(
    db: &mut PgConnection,
    start: String,
    end: String,
    private: bool,
) -> Result<Vec<PgRow>, Error> {
    let events = |source: &'static str, kind: &'static str| {
        Query::select()
            .columns(["id", "title", "starts_at", "ends_at", "time_zone"])
            .expr_as(Expr::Constant(kind.into()), "kind")
            .from(("private", source))
            .to_owned()
    };
    let mut q = events("planner_assigned", "assignment");
    if private {
        q.union(UnionType::All, events("planner_personal", "private"));
    }
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["title", "kind", "time_zone"])
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from_subquery(q, "e")
            .and_where(Expr::col("starts_at").lt(time(end)))
            .and_where(Expr::col("ends_at").gt(time(start)))
            .order_by(("e", "starts_at"), Order::Asc)
            .order_by(("e", "id"), Order::Asc)
            .limit(501),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}

fn busy(confirmed_only: bool, start: String, end: String) -> sea_query::SelectStatement {
    let source = if confirmed_only {
        "calendar_confirmed"
    } else {
        "planner_reserved"
    };
    Query::select()
        .from(("private", source))
        .and_where(Expr::col("starts_at").lt(time(end)))
        .and_where(Expr::col("ends_at").gt(time(start)))
        .take()
}
pub(super) async fn busy_periods(
    db: &mut PgConnection,
    confirmed_only: bool,
    start: String,
    end: String,
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        busy(confirmed_only, start, end)
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn has_conflict(
    db: &mut PgConnection,
    confirmed_only: bool,
    start: String,
    end: String,
) -> Result<bool, Error> {
    let (sql, args) = statement(
        busy(confirmed_only, start, end)
            .expr(Expr::Constant(1.into()))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
