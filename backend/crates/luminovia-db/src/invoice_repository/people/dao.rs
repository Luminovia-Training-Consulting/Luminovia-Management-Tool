use crate::invoice_repository::builder::{auth_uid, statement, text, uuid};
use sea_query::{Condition, Expr, ExprTrait, Func, Order, Query, extension::postgres::PgExpr};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn active(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational").eq(true)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn permissions(
    db: &mut PgConnection,
) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let visible = Query::select()
        .expr(Expr::val(true))
        .from(("private", "people_rateable"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("id").equals("target"))
            .expr(Expr::exists(visible))
            .from(("private", "people_rating_actor")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn rate(
    db: &mut PgConnection,
    person: &str,
    stars: i32,
    comment: &str,
    updated_at: Option<String>,
) -> Result<u64, sqlx::Error> {
    let table = ("private", "people_write_ratings");
    let (sql, args) = if let Some(at) = updated_at {
        statement(
            Query::update()
                .table(table)
                .value("stars", stars)
                .value("comment", comment)
                .value(
                    "updated_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                )
                .and_where(Expr::col("author_id").eq(auth_uid()))
                .and_where(Expr::col("person_id").eq(uuid(person))),
        )
    } else {
        statement(
            Query::insert()
                .into_table(table)
                .columns(["stars", "comment", "person_id", "author_id"])
                .values_panic([
                    Expr::val(stars),
                    Expr::val(comment),
                    uuid(person),
                    crate::invoice_repository::builder::auth_uid(),
                ]),
        )
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn directory(
    db: &mut PgConnection,
    search: &str,
    label: Option<String>,
    topic: Option<&str>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("luminovia_user_id"), "luminovia_user_id")
        .columns([
            "display_name",
            "bio_de",
            "bio_en",
            "time_zone",
            "country",
            "languages",
            "labels",
        ])
        .from_as(("private", "people_staff"), "s")
        .take();
    if !search.is_empty() {
        let pattern = crate::invoice_repository::builder::literal_pattern(search);
        let mut matches = Condition::any();
        for col in ["display_name", "bio_de", "bio_en"] {
            matches = matches.add(Expr::col(col).ilike(pattern.clone()));
        }
        matches = matches.add(text("luminovia_user_id").ilike(pattern));
        q.cond_where(matches);
    }
    if let Some(key) = label {
        let labels = Query::select()
            .expr(Expr::val(true))
            .from_function(Func::cust("unnest").arg(Expr::col(("s", "labels"))), "l")
            .and_where(Expr::from(Func::lower(Expr::col("l"))).eq(key))
            .take();
        q.and_where(Expr::exists(labels));
    }
    if let Some(id) = topic {
        let topics = Query::select()
            .column(("t", "id"))
            .from_as(("private", "people_topics"), "t")
            .and_where(Expr::col(("t", "user_id")).equals(("s", "id")))
            .and_where(Expr::col(("t", "id")).eq(uuid(id)))
            .take();
        q.and_where(Expr::exists(topics));
    }
    let (sql, args) = statement(
        q.order_by("display_name", Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(200),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
