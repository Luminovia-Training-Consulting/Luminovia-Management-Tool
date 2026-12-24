use super::{Cursor, DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::{
    amendments,
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use std::sync::LazyLock;
fn pins(run: &str) -> SelectStatement {
    Query::select()
        .expr(text("run_id"))
        .column("revision")
        .from(("private", "learning_file_pin_versions"))
        .and_where(Expr::col("run_id").eq(uuid(run)))
        .limit(50001)
        .take()
}
fn framework(run: &str, rev: i32) -> SelectStatement {
    Query::select()
        .expr(text("framework_id"))
        .column("framework_revision")
        .expr_as(text("competencies"), "competencies")
        .from(("private", "learning_file_pinned_framework"))
        .and_where(Expr::col("run_id").eq(uuid(run)))
        .and_where(Expr::col("revision").eq(rev))
        .take()
}
fn revisions(ids: &[&str]) -> SelectStatement {
    Query::select()
        .expr(text("id"))
        .column("revision")
        .from(("private", "learning_file_revisions"))
        .and_where(uuid_set("id", ids))
        .take()
}
fn metadata(keys: &[String], numbers: Vec<i32>) -> SelectStatement {
    let picked = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "resource",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(numbers).cast_as("integer[]")),
            "rev",
        )
        .take();
    Query::select()
        .expr(text("id"))
        .column("revision")
        .expr(text("content"))
        .from_as(("private", "learning_file_metadata"), "m")
        .join_subquery(
            JoinType::InnerJoin,
            picked,
            "picked",
            Expr::col(("m", "id"))
                .equals(("picked", "resource"))
                .and(Expr::col(("m", "revision")).equals(("picked", "rev"))),
        )
        .limit(129)
        .take()
}
pub(in crate::invoice_repository) fn allowed(name: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            pins(""),
            framework("", 0),
            revisions(&[]),
            metadata(&[], vec![]),
        ]
        .map(|q| q.build(PostgresQueryBuilder).0)
    });
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3]]);
    match name {
        "learning_file_pin_versions" => &LIST[0..1],
        "learning_file_pinned_framework" => &LIST[1..2],
        "learning_file_revisions" => &LIST[2..3],
        "learning_file_metadata" => &LIST[3..4],
        _ => &[],
    }
}
pub(super) async fn pin(db: &mut PgConnection, run: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&pins(run));
    let mut pins = amendments::reduce(db, sqlx::query_with(sql, args), 1).await?;
    let Some(revision) = pins.pop_first().and_then(|(_, rev)| rev) else {
        return Ok(None);
    };
    let (sql, args) = statement(&framework(run, revision));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
type Versions<'a> =
    std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<(String, i32)>> + Send + 'a>>;
pub(super) fn versions<'a>(db: &'a mut PgConnection, ids: &[&str]) -> Versions<'a> {
    let (sql, args) = statement(&revisions(ids));
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) async fn selected(
    db: &mut PgConnection,
    keys: &[String],
    numbers: Vec<i32>,
) -> Result<Vec<(String, i32, String)>> {
    let (sql, args) = statement(&metadata(keys, numbers));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
fn staff() -> Expr {
    Expr::col("manager").or(Expr::col("teacher"))
}
pub(super) async fn source(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .column(sea_query::Asterisk)
            .expr_as(text("run_id"), "run")
            .expr_as(text("version_id"), "file")
            .expr_as(text("organisation_id"), "org")
            .expr_as(text("deleted_at"), "deleted")
            .from(("private", "learning_file_visible"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(staff()),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn usage(
    db: &mut PgConnection,
    org: &str,
    file: &str,
    category: &str,
    after: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("run_id"), "run_id")
        .columns(["title", "audience"])
        .from(("private", "learning_file_visible"))
        .and_where(Expr::col("organisation_id").eq(uuid(org)))
        .and_where(Expr::col("version_id").eq(uuid(file)))
        .and_where(Expr::col("category").eq(category.to_owned()))
        .and_where(staff());
    if let Some(cursor) = after {
        q.and_where(Expr::col("run_id").gt(uuid(&cursor)));
    }
    let (sql, args) = statement(q.order_by("run_id", Order::Asc).limit(101));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn history(
    db: &mut PgConnection,
    key: &str,
    before: Option<i32>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.column("revision")
        .expr_as(text("content"), "content")
        .expr_as(text("changed_at"), "changed_at")
        .from(("private", "learning_file_history"))
        .and_where(Expr::col("resource_id").eq(uuid(key)));
    if let Some(n) = before {
        q.and_where(Expr::col("revision").lt(n));
    }
    let (sql, args) = statement(q.order_by("revision", Order::Desc).limit(21));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn archived(db: &mut PgConnection, c: Cursor) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .column("original_name")
        .expr_as(text("deleted_at"), "deleted_at")
        .from(("private", "learning_file_personal"))
        .and_where(Expr::col("deleted_at").is_not_null());
    if let (Some(at), Some(key)) = (c.at, c.key) {
        q.and_where(
            Expr::tuple([Expr::col("deleted_at"), Expr::col("id")]).lt(Expr::tuple([
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
                uuid(&key),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by("deleted_at", Order::Desc)
            .order_by("id", Order::Desc)
            .limit(c.limit as u64),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn retained(
    db: &mut PgConnection,
    kind: Option<String>,
    key: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.column("kind")
        .expr_as(text("id"), "id")
        .expr_as(text("version_id"), "version_id")
        .columns(["version", "original_name", "audience", "withdrawn"])
        .from(("private", "learning_file_retained"));
    if let (Some(kind), Some(key)) = (kind, key) {
        q.and_where(
            Expr::tuple([Expr::col("kind"), Expr::col("id")])
                .gt(Expr::tuple([Expr::val(kind), uuid(&key)])),
        );
    }
    let (sql, args) = statement(
        q.order_by("kind", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(51),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn bytes(value: Expr) -> Expr {
    Func::cust("pg_catalog.textsend")
        .arg(value.cast_as("text"))
        .into()
}
pub(super) async fn targets(
    db: &mut PgConnection,
    file: &str,
    audience: &str,
    org: &str,
    run: &str,
    needle: String,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
            .column(("c", "title"))
            .expr_as(Expr::col(("r", "id")).is_not_null(), "shared")
            .from_as(("private", "learning_file_publishers"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "learning_file_visible"),
                "r",
                Expr::col(("r", "run_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("r", "version_id")).eq(uuid(file)))
                    .and(Expr::col(("r", "audience")).eq(audience.to_owned()))
                    .and(Expr::col(("r", "category")).eq("material")),
            )
            .and_where(Expr::col(("c", "organisation_id")).eq(uuid(org)))
            .and_where(Expr::col(("c", "id")).ne(uuid(run)))
            .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
            .and_where(
                Expr::from(
                    Func::cust("strpos")
                        .arg(Func::lower(Expr::col(("c", "title"))))
                        .arg(needle),
                )
                .gt(0),
            )
            .order_by_expr(bytes(Expr::col(("c", "title"))), Order::Asc)
            .order_by(("c", "id"), Order::Asc)
            .limit(51),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn visible_page(course: Option<&str>, cursor: Option<&(String, String)>) -> SelectStatement {
    let name = bytes(Expr::col("original_name"));
    let mut q = Query::select()
        .column(("r", sea_query::Asterisk))
        .expr_as(text("id"), "key")
        .expr_as(text("run_id"), "course")
        .expr_as(text("deleted_at"), "deleted")
        .from_as(("private", "learning_file_visible"), "r")
        .and_where(Expr::col("deleted_at").is_null())
        .and_where(Expr::col("status").eq("clean"))
        .and_where(
            Expr::col("edition")
                .eq("internal")
                .or(Expr::col("valid_hash")),
        )
        .order_by_expr(name.clone(), Order::Asc)
        .order_by("id", Order::Asc)
        .limit(128)
        .take();
    if let Some(run) = course {
        q.and_where(Expr::col("run_id").eq(uuid(run)));
    }
    if let Some((last, id)) = cursor {
        q.and_where(
            Expr::tuple([name, Expr::col("id")])
                .gt(Expr::tuple([bytes(Expr::val(last.clone())), uuid(id)])),
        );
    }
    q
}
pub(super) async fn page(
    db: &mut PgConnection,
    course: Option<&str>,
    cursor: Option<&(String, String)>,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&visible_page(course, cursor));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[test]
fn cursor_and_order_use_the_same_bytes_and_id() {
    let (s, _) = statement(&visible_page(
        Some("run-id"),
        Some(&("Unterricht_Ö".into(), "key-id".into())),
    ));
    assert_eq!(s.0.matches("textsend").count(), 3);
    assert!(!s.0.contains("Unterricht_Ö"));
    assert!(s.0.contains("ORDER BY") && s.0.contains("LIMIT"));
}
