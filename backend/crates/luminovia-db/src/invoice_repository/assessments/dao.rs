//! Scope and review operations stay on the caller's authenticated transaction.
use super::{BAD, CONFLICT, INVALID, LIMIT, PgConnection, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    ordered_rows,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, Query};
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeSet, HashMap};
fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}
pub(super) async fn clear(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::delete().from_table(("private", "learning_effect_superseded_quiz_drafts")),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn course(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(actor().cast_as("text"), "actor")
            .columns(["edition", "staff", "manager", "learner", "writable"])
            .from(("private", "assessment_course")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn questions(
    db: &mut PgConnection,
    id: Option<String>,
    cursor: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .expr_as(text("created_at"), "created_at")
        .columns(["body", "answer"])
        .expr_as(Expr::col("version").cast_as("integer"), "version")
        .from_as(("private", "assessment_questions"), "q");
    if let Some(id) = id {
        q.and_where(Expr::col("id").eq(uuid(&id)));
    }
    if let Some((at, key)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")]).lt(Expr::tuple([
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
                uuid(&key),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("q", "created_at"), Order::Desc)
            .order_by(("q", "id"), Order::Desc)
            .limit(51),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn document(db: &mut PgConnection, key: &str) -> Result<bool> {
    let uploads = Query::select()
        .column("document_id")
        .from(("private", "assessment_upload"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "assess_exam_doc"))
            .and_where(Expr::col("id").in_subquery(uploads))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn papers(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["opens_at", "closes_at", "published_at", "questions"] {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.columns(["revision", "title", "second_reviewer_required"])
            .expr_as(Expr::col("pass_percent").cast_as("integer"), "pass_percent")
            .from(("private", "assessment_text_exams"))
            .order_by("revision", Order::Desc)
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn versions(
    db: &mut PgConnection,
    exam: i32,
    users: &[String],
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("learner_id"))
            .column("revision")
            .from_as(("private", "assessment_review_versions"), "v")
            .and_where(Expr::col("exam_revision").eq(exam))
            .and_where(uuid_set("learner_id", users))
            .order_by(("v", "learner_id"), Order::Asc)
            .order_by("revision", Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn current(
    db: &mut PgConnection,
    exam: i32,
    ids: &[String],
    heads: Vec<i32>,
) -> Result<Vec<PgRow>> {
    let keys = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "learner_id",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(heads).cast_as("integer[]")),
            "revision",
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("r", "learner_id")).cast_as("text"), "learner_id")
            .column(("r", "revision"))
            .expr_as(text("points"), "points")
            .column("feedback")
            .expr_as(text("released_at"), "released_at")
            .column("mine")
            .from_as(("private", "assessment_review_current"), "r")
            .join_subquery(
                JoinType::InnerJoin,
                keys,
                "k",
                Expr::col(("r", "learner_id"))
                    .equals(("k", "learner_id"))
                    .and(Expr::col(("r", "revision")).equals(("k", "revision"))),
            )
            .and_where(Expr::col("exam_revision").eq(exam)),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn attempts(db: &mut PgConnection, exam: i32, offset: i32) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("learner_id"), "learner_id")
            .column("display_name")
            .expr_as(text("submitted_at"), "submitted_at")
            .column("eligible")
            .from_as(("private", "assessment_text_attempts"), "t")
            .and_where(Expr::col("exam_revision").eq(exam))
            .and_where(Expr::col("learner_id").ne(actor()))
            .and_where(Expr::col("submitted_at").is_not_null())
            .order_by(("t", "learner_id"), Order::Asc)
            .limit(26)
            .offset(u64::try_from(offset).map_err(|_| BAD)?),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn roster(db: &mut PgConnection, offset: i32) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("display_name")
            .from(("private", "assessment_text_roster"))
            .and_where(Expr::col("eligible"))
            .and_where(Expr::col("status").eq(Expr::Constant("enrolled".into())))
            .order_by("display_name", Order::Asc)
            .order_by("user_id", Order::Asc)
            .limit(26)
            .offset(u64::try_from(offset).map_err(|_| BAD)?),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn submitted(db: &mut PgConnection, exam: i32, target: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("learner_id")
            .from(("private", "assess_text_submitted"))
            .and_where(Expr::col("exam_revision").eq(exam))
            .and_where(Expr::col("learner_id").eq(uuid(target)))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
type Head = (i32, String, String, bool, Option<bool>);
pub(super) async fn review(db: &mut PgConnection, exam: i32, target: &str) -> Result<Option<Head>> {
    let mut q = Query::select();
    q.column("revision")
        .from(("private", "assess_text_review"))
        .and_where(Expr::col("exam_revision").eq(exam))
        .and_where(Expr::col("learner_id").eq(uuid(target)))
        .lock(LockType::Update);
    let (sql, args) = statement(&q);
    let Some(revision) = ordered_rows::number(db, sqlx::query_with(sql, args)).await? else {
        return Ok(None);
    };
    let (sql, args) = statement(
        q.expr(text("points"))
            .column("feedback")
            .expr(Expr::col("released_at").is_not_null())
            .expr(Expr::col("assessed_by").eq(actor()))
            .and_where(Expr::col("revision").eq(revision)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) type ReviewHead = (i32, String, String, bool);

pub(super) struct PendingReview {
    pub(super) learner_id: String,
    pub(super) revision: i32,
    pub(super) points: String,
    pub(super) feedback: String,
}

pub(super) async fn filter_locked_ids(
    db: &mut PgConnection,
    view: &'static str,
    col: &'static str,
    exam: Option<i32>,
    ids: &[String],
) -> Result<Vec<String>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = Query::select();
    q.expr_as(text(col), "key")
        .from_as(("private", view), "v")
        .and_where(uuid_set(col, ids))
        .order_by(("v", col), Order::Asc)
        .lock(LockType::Share);
    if let Some(exam_revision) = exam {
        q.and_where(Expr::col("exam_revision").eq(exam_revision));
    }
    let (sql, args) = statement(&q);
    let rows: Vec<String> = sqlx::query_scalar_with(sql, args).fetch_all(db).await?;
    let mut seen = BTreeSet::new();
    Ok(rows
        .into_iter()
        .filter(|key| seen.insert(key.clone()))
        .collect())
}

pub(super) async fn review_heads(
    db: &mut PgConnection,
    exam: i32,
    users: &[String],
) -> Result<HashMap<String, ReviewHead>> {
    let mut result = HashMap::new();
    if users.is_empty() {
        return Ok(result);
    }
    let (sql, args) = statement(
        Query::select()
            .expr(text("learner_id"))
            .column("revision")
            .from_as(("private", "assess_text_review"), "r")
            .and_where(Expr::col("exam_revision").eq(exam))
            .and_where(uuid_set("learner_id", users))
            .order_by(("r", "learner_id"), Order::Asc)
            .order_by(("r", "revision"), Order::Desc)
            .lock(LockType::Update),
    );
    let versions = ordered_rows::first(&mut *db, sqlx::query_with(sql, args)).await?;
    if versions.is_empty() {
        return Ok(result);
    }
    let mut ids = Vec::with_capacity(versions.len());
    let mut heads = Vec::with_capacity(versions.len());
    for row in versions {
        ids.push(row.try_get::<String, _>(0)?);
        heads.push(row.try_get::<i32, _>(1)?);
    }
    let expected_len = ids.len();
    let keys = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "learner_id",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(heads).cast_as("integer[]")),
            "revision",
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("r", "learner_id")).cast_as("text"), "learner_id")
            .column(("r", "revision"))
            .expr_as(Expr::col(("r", "points")).cast_as("text"), "points")
            .column(("r", "feedback"))
            .expr(Expr::col(("r", "released_at")).is_not_null())
            .from_as(("private", "assess_text_review"), "r")
            .join_subquery(
                JoinType::InnerJoin,
                keys,
                "k",
                Expr::col(("r", "learner_id"))
                    .equals(("k", "learner_id"))
                    .and(Expr::col(("r", "revision")).equals(("k", "revision"))),
            )
            .and_where(Expr::col(("r", "exam_revision")).eq(exam)),
    );
    let rows: Vec<(String, i32, String, String, bool)> =
        sqlx::query_as_with(sql, args).fetch_all(db).await?;
    for (learner_id, revision, points, feedback, released) in rows {
        if result
            .insert(learner_id, (revision, points, feedback, released))
            .is_some()
        {
            return Err(INVALID);
        }
    }
    if result.len() != expected_len {
        return Err(CONFLICT);
    }
    Ok(result)
}

pub(super) async fn insert_reviews(
    db: &mut PgConnection,
    run: &str,
    exam_revision: i32,
    inserts: Vec<PendingReview>,
) -> Result<()> {
    if inserts.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assess_text_review"))
            .columns([
                "run_id",
                "exam_revision",
                "learner_id",
                "revision",
                "points",
                "feedback",
                "assessed_by",
            ])
            .values_from_panic(inserts.into_iter().map(|item| {
                [
                    uuid(run),
                    Expr::val(exam_revision),
                    uuid(&item.learner_id),
                    Expr::val(item.revision),
                    Expr::val(item.points).cast_as("text").cast_as("jsonb"),
                    Expr::val(item.feedback),
                    actor(),
                ]
            })),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
