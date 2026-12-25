//! Bound reads for material package completion state.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Order, Query};
use sqlx::PgConnection;
pub(super) async fn completed(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .column("item_id")
            .from(("private", "materials_completed"))
            .order_by("item_id", Order::Asc)
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

fn at(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

pub(super) async fn lock_package(
    db: &mut PgConnection,
    key: &str,
    h5p: bool,
) -> Result<bool, sqlx::Error> {
    let source = if h5p {
        "materials_do_h5p"
    } else {
        "materials_do_scorm"
    };
    let (sql, args) = statement(
        Query::select()
            .column("version_id")
            .from(("private", source))
            .and_where(Expr::col("version_id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn score(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(Option<String>, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("best_score"))
            .expr(text("completed_at"))
            .from(("private", "materials_do_score"))
            .and_where(Expr::col("version_id").eq(uuid(key)))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn save_score(
    db: &mut PgConnection,
    key: &str,
    existing: bool,
    completion: bool,
    best: Option<&str>,
    when: &str,
) -> Result<bool, sqlx::Error> {
    let best = Expr::val(best.map(str::to_owned))
        .cast_as("text")
        .cast_as("numeric");
    let (sql, args) = if existing {
        let mut query = Query::update();
        query
            .table(("private", "materials_do_score"))
            .value("updated_at", at(when))
            .value("best_score", best)
            .and_where(Expr::col("version_id").eq(uuid(key)));
        if completion {
            query.value("completed_at", at(when));
        }
        statement(&query)
    } else {
        let mut fields = vec!["version_id", "user_id", "best_score", "updated_at"];
        let mut values = vec![
            uuid(key),
            crate::invoice_repository::builder::auth_uid(),
            best,
            at(when),
        ];
        if completion {
            fields.push("completed_at");
            values.push(at(when));
        }
        statement(
            Query::insert()
                .into_table(("private", "materials_do_score"))
                .columns(fields)
                .values_panic(values),
        )
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn mark_completed(
    db: &mut PgConnection,
    key: &str,
    item: &str,
    reportable: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "materials_do_completed"))
            .columns(["version_id", "user_id", "item_id", "reportable"])
            .values_panic([
                uuid(key),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(item.to_owned()),
                Expr::val(reportable),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn withdraw(
    db: &mut PgConnection,
    key: &str,
    h5p: bool,
    when: &str,
) -> Result<(), sqlx::Error> {
    let target = if h5p {
        "materials_do_practice"
    } else {
        "materials_do_publish"
    };
    let (sql, args) = statement(
        Query::update()
            .table(("private", target))
            .value("withdrawn_at", at(when))
            .and_where(Expr::col("version_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn practice(
    db: &mut PgConnection,
    key: &str,
    title: &str,
    practice: bool,
    when: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "materials_do_practice"))
            .value("title", title.to_owned())
            .value("practice", practice)
            .value("published_at", at(when))
            .and_where(Expr::col("version_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn at_publish_limit(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "materials_do_publish"))
            .and_where(Expr::col("published_at").is_not_null())
            .and_where(Expr::col("withdrawn_at").is_null())
            .limit(1)
            .offset(19),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn publish(
    db: &mut PgConnection,
    key: &str,
    title: &str,
    lessons: String,
    playback: &str,
    when: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "materials_do_publish"))
            .value("title", title.to_owned())
            .value(
                "lessons",
                Expr::val(lessons).cast_as("text").cast_as("jsonb"),
            )
            .value("published_at", at(when))
            .value("playback", playback.to_owned())
            .and_where(Expr::col("version_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
