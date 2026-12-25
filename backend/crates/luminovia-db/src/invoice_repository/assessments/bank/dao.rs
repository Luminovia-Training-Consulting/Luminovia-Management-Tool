use super::super::Result;
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn search(
    db: &mut PgConnection,
    include: bool,
    needle: &str,
    offset: i32,
) -> Result<Vec<PgRow>> {
    let prompt = Func::lower(Expr::col("content").cast_json_field("prompt"));
    let topic = Func::lower(Expr::col("topic"));
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("revision")
            .expr_as(Expr::col("content").cast_as("text"), "content")
            .columns(["topic", "difficulty", "archived"])
            .expr_as(Expr::col("attribution").cast_as("text"), "attribution")
            .column("own")
            .from(("private", "assessment_bank"))
            .and_where(Expr::val(include).or(Expr::col("archived").eq(false)))
            .and_where(
                Func::cust("pg_catalog.strpos")
                    .arg(topic)
                    .arg(needle)
                    .gt(0)
                    .or(Func::cust("pg_catalog.strpos")
                        .arg(prompt)
                        .arg(needle)
                        .gt(0)),
            )
            .order_by("id", sea_query::Order::Asc)
            .limit(21)
            .offset(offset as u64),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
use crate::invoice_repository::builder::{uuid, uuid_set};
use sea_query::{OnConflict, Order, extension::postgres::PgExpr};
fn json(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("jsonb")
}
pub(super) async fn ensure(db: &mut PgConnection, key: &str) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_head"))
            .columns(["id", "organisation_id", "author_id", "revision"])
            .select_from_checked(
                Query::select()
                    .expr(uuid(key))
                    .column("organisation_id")
                    .expr(crate::invoice_repository::builder::auth_uid())
                    .expr(Expr::val(1))
                    .from(("private", "assessment_course"))
                    .take(),
            )
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
type Item = (i32, String, String, String, bool);
pub(super) async fn current(db: &mut PgConnection, key: &str) -> Result<Option<Item>> {
    let (s, a) = statement(
        Query::select()
            .column("revision")
            .expr(text("content"))
            .columns(["topic", "difficulty", "archived"])
            .from(("private", "assessment_bank"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn save(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    body: String,
    topic: &str,
    difficulty: &str,
    hidden: bool,
) -> Result<bool> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_items"))
            .columns([
                "question_id",
                "revision",
                "content",
                "topic",
                "difficulty",
                "archived",
                "created_by",
            ])
            .values_panic([
                uuid(key),
                Expr::val(next),
                json(body),
                Expr::val(topic),
                Expr::val(difficulty),
                Expr::val(hidden),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    let (s, a) = statement(
        Query::update()
            .table(("private", "assess_bank_head"))
            .value("revision", next)
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) struct Link {
    pub position: usize,
    pub key: String,
    pub revision: i32,
}
pub(super) async fn sources(
    db: &mut PgConnection,
    links: &[Link],
) -> Result<Vec<(String, i32, String)>> {
    let ids: Vec<_> = links.iter().map(|l| l.key.as_str()).collect();
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "assess_bank_source"))
            .and_where(uuid_set("id", &ids))
            .order_by("id", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    let keys = links
        .iter()
        .map(|l| Expr::tuple([uuid(&l.key), Expr::val(l.revision)]));
    let (s, a) = statement(
        Query::select()
            .expr(text("question_id"))
            .column("revision")
            .expr(text("content"))
            .from(("private", "assessment_sources"))
            .and_where(Expr::tuple([Expr::col("question_id"), Expr::col("revision")]).is_in(keys)),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn advance(
    db: &mut PgConnection,
    run: &str,
    expected: i32,
    next: i32,
) -> Result<bool> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_quiz"))
            .columns(["run_id"])
            .values_panic([uuid(run)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    let (s, a) = statement(
        Query::update()
            .table(("private", "assess_bank_quiz"))
            .value("version", next)
            .and_where(Expr::col("version").eq(expected)),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn version(
    db: &mut PgConnection,
    run: &str,
    next: i32,
    questions: String,
    threshold: i32,
    attempts: i32,
    published: bool,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_versions"))
            .columns([
                "run_id",
                "version",
                "questions",
                "pass_percent",
                "max_attempts",
                "published",
            ])
            .values_panic([
                uuid(run),
                Expr::val(next),
                json(questions),
                Expr::val(threshold),
                Expr::val(attempts),
                Expr::val(published),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn link(
    db: &mut PgConnection,
    run: &str,
    next: i32,
    links: &[Link],
) -> Result<bool> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_links"))
            .columns([
                "run_id",
                "quiz_version",
                "position",
                "question_id",
                "question_revision",
            ])
            .values_from_panic(links.iter().map(|l| {
                [
                    uuid(run),
                    Expr::val(next),
                    Expr::val(l.position as i32),
                    uuid(&l.key),
                    Expr::val(l.revision),
                ]
            })),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == links.len() as u64)
}
pub(super) async fn pool(db: &mut PgConnection, run: &str, next: i32, draw: i32) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_bank_pool"))
            .columns(["run_id", "quiz_version", "draw_count"])
            .values_panic([uuid(run), Expr::val(next), Expr::val(draw)]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
