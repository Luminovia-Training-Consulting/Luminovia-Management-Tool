//! Bound SQL for coursework moderation transitions.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, UpdateStatement};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn round(db: &mut PgConnection, n: i32) -> Result<Option<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr(Expr::col("stage"))
        .expr_as(
            Expr::col("scoring_rubric").cast_as("text"),
            "scoring_rubric",
        )
        .from(("private", "coursework_rounds"))
        .and_where(Expr::col("round_number").eq(n));
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

fn cast(value: Option<String>, ty: &'static str) -> Expr {
    Expr::val(value).cast_as("text").cast_as(ty)
}

async fn changed(db: &mut PgConnection, query: &UpdateStatement) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(query);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn last(db: &mut PgConnection) -> Result<Option<(i32, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("round_number").cast_as("int"))
            .column("stage")
            .from(("private", "coursework_rounds"))
            .order_by("round_number", Order::Desc)
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn definition(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("title")
            .expr_as(text("rubric"), "rubric")
            .from(("private", "coursework_definitions"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version))
            .and_where(Expr::col("published_version").equals("version")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn open(
    db: &mut PgConnection,
    run: &str,
    round: i32,
    prompt: &str,
    snapshot: Option<String>,
    scoring: Option<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "cw_peer_rounds"))
            .columns([
                "run_id",
                "round_number",
                "prompt",
                "assignment_rubric",
                "scoring_rubric",
            ])
            .values_panic([
                uuid(run),
                Expr::val(round),
                Expr::val(prompt.to_owned()),
                cast(snapshot, "jsonb"),
                cast(scoring, "jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn eligible_entry(db: &mut PgConnection, key: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "coursework_entries"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(
                Expr::col("attachment_version")
                    .is_null()
                    .or(Expr::col("mime_type").is_not_null()),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn approve_entry(
    db: &mut PgConnection,
    key: &str,
    revision: i32,
) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_approve"))
            .value("approved", true)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("revision").eq(revision)),
    )
    .await
}

pub(super) async fn own(
    db: &mut PgConnection,
) -> Result<Option<(i32, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr(text("attachment_version"))
            .from(("private", "cw_peer_own"))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn withdraw(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(Query::delete().from_table(("private", "cw_peer_own")));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn at_capacity(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "cw_peer_capacity"))
            .limit(1)
            .offset(59),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert_entry(
    db: &mut PgConnection,
    run: &str,
    round: i32,
    body: &str,
    attachment: Option<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "cw_peer_own"))
            .columns([
                "run_id",
                "round_number",
                "user_id",
                "body",
                "attachment_version",
            ])
            .values_panic([
                uuid(run),
                Expr::val(round),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(body.to_owned()),
                cast(attachment, "uuid"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_entry(
    db: &mut PgConnection,
    body: &str,
    attachment: Option<String>,
    revision: i32,
) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_own"))
            .value("body", body.to_owned())
            .value("attachment_version", cast(attachment, "uuid"))
            .value("approved", false)
            .value("revision", revision + 1)
            .and_where(Expr::col("revision").eq(revision)),
    )
    .await
}

pub(super) async fn approved(db: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "coursework_entries"))
            .and_where(Expr::col("approved"))
            .limit(61),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn pairs(
    db: &mut PgConnection,
    run: &str,
    round: i32,
    ids: Vec<String>,
    authors: Vec<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "cw_peer_matches"))
            .columns(["run_id", "round_number", "reviewer_entry", "author_entry"])
            .values_from_panic(ids.iter().zip(authors.iter()).map(|(reviewer, author)| {
                [uuid(run), Expr::val(round), uuid(reviewer), uuid(author)]
            })),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn has_moderated(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "coursework_moderation"))
            .and_where(Expr::col("approved"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn stage(db: &mut PgConnection, stage: &str) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_rounds"))
            .value("stage", stage.to_owned()),
    )
    .await
}

pub(super) async fn approve_feedback(
    db: &mut PgConnection,
    key: &str,
) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_matches"))
            .value("approved", true)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("feedback").is_not_null()),
    )
    .await
}

pub(super) async fn resolve(
    db: &mut PgConnection,
    key: &str,
    keep: bool,
    body: &str,
) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_matches"))
            .value("approved", keep)
            .value("resolution", body.to_owned())
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("dispute").is_not_null())
            .and_where(Expr::col("resolution").is_null()),
    )
    .await
}

pub(super) async fn feedback(
    db: &mut PgConnection,
    body: &str,
    marks: Option<String>,
) -> Result<bool, sqlx::Error> {
    let same_marks = marks.as_ref().map_or_else(
        || Expr::col("scores").is_null(),
        |marks| Expr::col("scores").eq(cast(Some(marks.clone()), "jsonb")),
    );
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_outgoing"))
            .value("feedback", body.to_owned())
            .value("scores", cast(marks, "jsonb"))
            .and_where(
                Expr::col("feedback")
                    .is_null()
                    .or(Expr::col("feedback").eq(body.to_owned()).and(same_marks)),
            ),
    )
    .await
}

pub(super) async fn dispute(db: &mut PgConnection, body: &str) -> Result<bool, sqlx::Error> {
    changed(
        db,
        Query::update()
            .table(("private", "cw_peer_incoming"))
            .value("dispute", body.to_owned())
            .and_where(Expr::col("approved"))
            .and_where(Expr::col("resolution").is_null())
            .and_where(
                Expr::col("dispute")
                    .is_null()
                    .or(Expr::col("dispute").eq(body.to_owned())),
            ),
    )
    .await
}
