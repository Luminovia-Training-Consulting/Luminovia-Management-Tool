use crate::invoice_repository::{
    builder::{literal_pattern, statement, text, uuid},
    period::Cursor,
};
use futures_core::stream::BoxStream;
use sea_query::{
    Expr, ExprTrait, Func, LikeExpr, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, postgres::PgRow};
type Rows<'a> = BoxStream<'a, Result<PgRow, sqlx::Error>>;

fn inbox_query(
    cursor: &Cursor,
    own: bool,
    status: Option<&[&str]>,
    search: &str,
) -> SelectStatement {
    let mut q = Query::select()
        .expr_as(text("id"), "id")
        .columns(["title", "category", "status", "priority", "version"])
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("updated_at"), "updated_at")
        .columns(["requester_name", "assigned_name", "mine"])
        .from_as(("private", "assist_tickets"), "t")
        .take();
    if own {
        q.and_where(Expr::col("mine").eq(true));
    }
    if let Some(filters) = status {
        q.and_where(
            text("status").eq(sea_query::extension::postgres::PgFunc::any(
                Expr::val(filters.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
                    .cast_as("text[]"),
            )),
        );
    }
    if !search.is_empty() {
        let haystack = Expr::col(("t", "title"))
            .concatenate(" ")
            .concatenate(Expr::col(("t", "description")));
        q.and_where(
            Expr::from(Func::lower(haystack))
                .like(LikeExpr::new(literal_pattern(search)).escape('\\')),
        );
    }
    if let (Some(at), Some(key)) = (&cursor.at, &cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col(("t", "updated_at")), Expr::col(("t", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                    uuid(key),
                ],
            )),
        );
    }
    q.order_by(("t", "updated_at"), Order::Desc)
        .order_by(("t", "id"), Order::Desc)
        .limit(cursor.limit as u64 + 1)
        .take()
}

pub(super) async fn inbox(
    db: &mut PgConnection,
    cursor: &Cursor,
    own: bool,
    status: Option<&[&str]>,
    search: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&inbox_query(cursor, own, status, search));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) enum Activity {
    Messages,
    Events,
    Attachments,
}
pub(super) fn activity<'a>(db: &'a mut PgConnection, key: &str, activity: Activity) -> Rows<'a> {
    let mut q = Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("created_at"), "created_at")
        .take();
    match activity {
        Activity::Messages => q
            .columns(["author_name", "body", "internal"])
            .from_as(("private", "assist_messages"), "t"),
        Activity::Events => q
            .columns([
                "actor_name",
                "action",
                "reason",
                "previous_status",
                "new_status",
            ])
            .from_as(("private", "assist_events"), "t"),
        Activity::Attachments => q
            .expr_as(text("document_id"), "document_id")
            .expr_as(text("version_id"), "version_id")
            .columns(["name", "internal"])
            .from_as(("private", "assist_files"), "t"),
    };
    let (sql, args) = statement(
        q.and_where(Expr::col("ticket_id").eq(uuid(key)))
            .order_by(("t", "created_at"), Order::Asc)
            .order_by(("t", "id"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) fn report(db: &mut PgConnection) -> Rows<'_> {
    let (sql, args) = statement(
        Query::select()
            .columns(["category", "status"])
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("resolved_at"), "resolved_at")
            .from(("private", "assist_report"))
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) enum Choice {
    Staff,
    Courses,
    Claims,
    Organisations,
}
pub(super) async fn options(
    db: &mut PgConnection,
    choice: Choice,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select().expr(text("id")).take();
    match choice {
        Choice::Staff => q
            .column("name")
            .from(("private", "assist_staff"))
            .order_by("name", Order::Asc)
            .order_by(("assist_staff", "id"), Order::Asc)
            .limit(50001),
        Choice::Courses => q
            .column("label")
            .from(("private", "assist_courses"))
            .order_by("created_at", Order::Desc)
            .limit(200),
        Choice::Claims => q
            .column("label")
            .from(("private", "assist_claims"))
            .order_by("created_at", Order::Desc)
            .limit(200),
        Choice::Organisations => q
            .column("label")
            .from(("private", "assist_organisations"))
            .order_by("label", Order::Asc)
            .limit(200),
    };
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

#[test]
fn inbox_pushes_filters_search_and_pagination_to_sql() {
    let cursor = Cursor {
        at: Some("cursor-time".into()),
        key: Some("ticket-key".into()),
        limit: 40,
    };
    let (filtered, _) = statement(&inbox_query(
        &cursor,
        true,
        Some(&["open", "in_progress"]),
        "literal %_\\",
    ));
    assert!(str::contains(&filtered.0, r#""mine" ="#));
    assert!(str::contains(&filtered.0, "ANY("));
    assert!(
        str::contains(&filtered.0, "LOWER(")
            && str::contains(&filtered.0, "LIKE")
            && str::contains(&filtered.0, "ESCAPE")
    );
    assert!(str::contains(&filtered.0, r#""t"."description""#));
    let (projection, _) = filtered.0.split_once(" FROM ").unwrap_or((&filtered.0, ""));
    assert!(!str::contains(projection, "description"));
    assert!(!str::contains(&filtered.0, "literal %_"));
    assert!(!str::contains(&filtered.0, "cursor-time"));
    assert!(!str::contains(&filtered.0, "ticket-key"));
    assert!(str::contains(&filtered.0, "ORDER BY") && str::contains(&filtered.0, "LIMIT"));
    let (empty, _) = statement(&inbox_query(&cursor, false, None, ""));
    assert!(!str::contains(&empty.0, "LIKE") && !str::contains(&empty.0, "description"));
}
