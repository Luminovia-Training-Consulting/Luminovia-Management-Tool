//! Bound projections and mutations for training block review.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn template_statement(title: String, description: String) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::{Condition, Func, JoinType};

    let write = Query::update()
        .table(("private", "block_edit_templates"))
        .value("title", title)
        .value("description", description)
        .returning_all()
        .take();
    // The original activity excludes operational timestamps and records a
    // missing prior row as a change. The final count includes unchanged rows.
    let fields = |alias: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    let mut events = business("course_templates", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "block_edit_templates"),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .cond_where(
            Condition::any()
                .add(Expr::col(("previous", "id")).is_null())
                .add(fields("c").ne(fields("previous"))),
        );
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}

pub(super) async fn save_template(
    db: &mut PgConnection,
    title: String,
    description: String,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&template_statement(title, description));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn block_edit_template_hooks() -> &'static [ActivityHook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(template_statement(String::new(), String::new())));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn offers(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .columns(["code", "department", "status", "provisional"])
            .from(("private", "block_offers"))
            .and_where(uuid_set("job_id", keys)),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn detail(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .columns([
                "version",
                "status",
                "title",
                "code",
                "department",
                "description",
                "terms",
                "provisional",
            ])
            .expr(text("total_amount"))
            .columns([
                "currency",
                "rate_unit",
                "response",
                "delivery_type",
                "location",
            ])
            .from(("private", "block_jobs"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn responses(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<PgRow>, crate::invoice_repository::ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .columns(["name", "response"])
            .from(("private", "block_answers"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .order_by("changed_at", Order::Asc)
            .order_by("lecturer_id", Order::Asc)
            .limit(50001),
    );
    crate::invoice_repository::period::bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn authorize(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value("authorized_publication", true)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn review(
    db: &mut PgConnection,
    key: &str,
    reviewed: &str,
    provisional: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value(
                "reviewed",
                Expr::val(reviewed.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            )
            .value("provisional", provisional)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn version(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    prior: i32,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value("version", next)
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(prior)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn imports(db: &mut PgConnection, org: &str) -> super::Result<Vec<PgRow>> {
    use sea_query::{JoinType, extension::postgres::PgExpr};
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("b", "job_id")).cast_as("text"), "job_id")
            .column(("b", "external_id"))
            .expr_as(
                Expr::col(("b", "reviewed")).cast_json_field("title"),
                "reviewed_title",
            )
            .column(("j", "title"))
            .expr_as(Expr::col(("b", "reviewed")).cast_json_field("code"), "code")
            .expr_as(
                Expr::col(("b", "source")).cast_json_field("code"),
                "original_code",
            )
            .expr_as(
                Expr::col(("b", "source")).cast_json_field("department"),
                "department",
            )
            .columns([("j", "status"), ("b", "provisional")])
            .from_as(("private", "block_originals"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "block_jobs"),
                "j",
                Expr::col(("j", "job_id")).equals(("b", "job_id")),
            )
            .and_where(Expr::col(("b", "organisation_id")).eq(uuid(org)))
            .limit(crate::invoice_repository::MAX_PAYMENTS as u64 + 1),
    );
    super::bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
