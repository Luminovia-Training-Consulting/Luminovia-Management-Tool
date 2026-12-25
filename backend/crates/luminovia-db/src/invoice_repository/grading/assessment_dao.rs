use crate::invoice_repository::builder::{statement, uuid};
use futures_core::stream::BoxStream;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Order, Query, SelectStatement, UnionType,
};
use sqlx::{Error, PgConnection, postgres::PgRow};

fn json(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("jsonb")
}
pub(super) struct Policy<'a> {
    pub run: &'a str,
    pub version: i32,
    pub threshold: i32,
    pub missing: &'a str,
    pub separate: bool,
    pub items: String,
    pub groups: String,
}
pub(super) async fn save_policy(db: &mut PgConnection, p: Policy<'_>) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "grading_write_policy"))
            .columns([
                "run_id",
                "version",
                "threshold",
                "missing_required",
                "separate_reviewer",
                "items",
                "created_by",
                "categories",
            ])
            .values_panic([
                uuid(p.run),
                Expr::val(p.version),
                Expr::val(p.threshold),
                Expr::val(p.missing),
                Expr::val(p.separate),
                json(p.items),
                crate::invoice_repository::builder::auth_uid(),
                json(p.groups),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) struct Change<'a> {
    pub run: &'a str,
    pub user: &'a str,
    pub version: i32,
    pub revision: i32,
    pub reason: &'a str,
}
pub(super) async fn exempt(
    db: &mut PgConnection,
    c: Change<'_>,
    key: &str,
    excused: bool,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "grading_write_exemption"))
            .columns([
                "run_id",
                "user_id",
                "policy_version",
                "item_key",
                "revision",
                "excused",
                "reason",
                "created_by",
            ])
            .values_panic([
                uuid(c.run),
                uuid(c.user),
                Expr::val(c.version),
                Expr::val(key),
                Expr::val(c.revision),
                Expr::val(excused),
                Expr::val(c.reason),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn review(
    db: &mut PgConnection,
    c: Change<'_>,
    released: i32,
    fingerprint: String,
    body: String,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "grading_write_review"))
            .columns([
                "run_id",
                "user_id",
                "revision",
                "policy_version",
                "prior_release",
                "fingerprint",
                "snapshot",
                "reason",
                "reviewed_by",
            ])
            .values_panic([
                uuid(c.run),
                uuid(c.user),
                Expr::val(c.revision),
                Expr::val(c.version),
                Expr::val(released),
                Expr::val(fingerprint),
                json(body),
                Expr::val(c.reason),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn field(table: &'static str, col: &'static str, ty: &'static str) -> Expr {
    Expr::col((table, col)).cast_as(ty)
}
fn quiz() -> SelectStatement {
    Query::select()
        .from_as(("private", "grading_subject"), "s")
        .join_as(
            InnerJoin,
            ("private", "grading_revisions"),
            "g",
            Expr::col(("g", "user_id"))
                .equals(("s", "user_id"))
                .and(Expr::col(("s", "assessor"))),
        )
        .join_as(
            InnerJoin,
            ("private", "grading_policies"),
            "p",
            Expr::col(("p", "version")).equals(("g", "policy_version")),
        )
        .take()
}
pub(super) fn revisions(
    db: &mut PgConnection,
    need_quiz: bool,
    timed: bool,
    written: bool,
) -> BoxStream<'_, Result<PgRow, Error>> {
    let empty = || Expr::Constant(Option::<i32>::None.into()).cast_as("integer");
    let timed = Query::select()
        .expr(Expr::Constant("timed".into()))
        .expr(Expr::col("version").cast_as("integer"))
        .expr(empty())
        .from(("private", "grading_timed"))
        .and_where(Expr::val(timed))
        .take();
    let learners = Query::select()
        .column("user_id")
        .from(("private", "grading_subject"))
        .take();
    let written = Query::select()
        .expr(Expr::Constant("written".into()))
        .expr(field("e", "revision", "integer"))
        .expr(field("r", "revision", "integer"))
        .from_as(("private", "grading_exams"), "e")
        .join_as(
            LeftJoin,
            ("private", "grading_scores"),
            "r",
            Expr::col(("r", "exam_revision"))
                .equals(("e", "revision"))
                .and(Expr::col(("r", "learner_id")).in_subquery(learners)),
        )
        .and_where(Expr::val(written))
        .take();
    let (sql, args) = statement(
        quiz()
            .expr_as(Expr::Constant("quiz".into()), "kind")
            .expr_as(field("g", "revision", "integer"), "rev")
            .expr_as(empty(), "review")
            .and_where(Expr::val(need_quiz))
            .union(UnionType::All, timed)
            .union(UnionType::All, written),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn evidence(
    db: &mut PgConnection,
    quiz_key: Option<i32>,
    timed_key: Option<i32>,
    exam: Option<i32>,
    review: Option<i32>,
) -> Result<PgRow, Error> {
    let quiz = quiz()
        .expr_as(field("g", "source_score", "integer"), "source_score")
        .expr_as(field("g", "grade_percent", "text"), "grade_percent")
        .column(("g", "grade_label"))
        .expr_as(field("g", "revision", "integer"), "revision")
        .expr_as(field("g", "attempt_id", "text"), "attempt_id")
        .expr_as(field("g", "quiz_version", "integer"), "quiz_version")
        .column(("p", "scheme"))
        .expr_as(field("p", "bands", "text"), "bands")
        .and_where(Expr::col(("g", "revision")).eq(quiz_key))
        .take();
    let timed = Query::select()
        .expr_as(Expr::col("version").cast_as("integer"), "timed_version")
        .expr_as(Expr::col("score").cast_as("text"), "timed_score")
        .from(("private", "grading_timed"))
        .and_where(Expr::col("version").eq(timed_key))
        .take();
    let written = Query::select()
        .expr_as(field("e", "revision", "integer"), "exam_revision")
        .expr_as(field("e", "questions", "text"), "questions")
        .expr_as(field("r", "revision", "integer"), "review_revision")
        .expr_as(field("r", "points", "text"), "points")
        .from_as(("private", "grading_exams"), "e")
        .join_as(
            InnerJoin,
            ("private", "grading_scores"),
            "r",
            Expr::col(("r", "exam_revision")).equals(("e", "revision")),
        )
        .join_as(
            InnerJoin,
            ("private", "grading_subject"),
            "s",
            Expr::col(("s", "user_id")).equals(("r", "learner_id")),
        )
        .and_where(Expr::col(("e", "revision")).eq(exam))
        .and_where(Expr::col(("r", "revision")).eq(review))
        .take();
    let seed = Query::select().expr(Expr::Constant(1.into())).take();
    let mut q = Query::select();
    q.from_subquery(seed, "seed");
    for (name, data) in [("q", quiz), ("t", timed), ("w", written)] {
        q.column((name, sea_query::Asterisk)).join_subquery(
            LeftJoin,
            data,
            name,
            Expr::Constant(true.into()),
        );
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_one(db).await
}

pub(super) fn scores(
    db: &mut PgConnection,
    revision: i32,
    after: Option<String>,
    cutoff: String,
) -> BoxStream<'_, Result<PgRow, Error>> {
    let at = Expr::val(cutoff).cast_as("text").cast_as("timestamptz");
    let matching = |alias: &'static str| {
        Expr::col((alias, "exam_revision"))
            .equals(("s", "exam_revision"))
            .and(Expr::col((alias, "learner_id")).equals(("s", "learner_id")))
            .and(Expr::col((alias, "released_at")).lte(at.clone()))
    };
    let released = Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as(("private", "grading_scores"), "r")
        .and_where(matching("r"))
        .take();
    let mut page = Query::select();
    page.columns([
        "learner_id",
        "display_name",
        "submitted_at",
        "exam_revision",
    ])
    .from_as(("private", "grading_submissions"), "s")
    .and_where(Expr::col(("s", "exam_revision")).eq(revision))
    .and_where(Expr::exists(released));
    if let Some(after) = after {
        page.and_where(Expr::col(("s", "learner_id")).gt(uuid(&after)));
    }
    page.order_by(("s", "learner_id"), Order::Asc).limit(101);
    let (sql, args) = statement(
        Query::select()
            .expr_as(field("s", "learner_id", "text"), "learner_id")
            .column(("s", "display_name"))
            .expr_as(field("s", "submitted_at", "text"), "submitted_at")
            .expr_as(field("g", "revision", "integer"), "revision")
            .expr_as(field("g", "points", "text"), "points")
            .expr_as(field("g", "released_at", "text"), "released_at")
            .from_subquery(page, "s")
            .join_as(InnerJoin, ("private", "grading_scores"), "g", matching("g")),
    );
    sqlx::query_with(sql, args).fetch(db)
}
