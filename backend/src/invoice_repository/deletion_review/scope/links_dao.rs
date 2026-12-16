//! All identifiers feeding a subsequent selector pass through UUID validation.
//! Each subquery keeps its own overflow sentinel, independent of UNION order.
use super::{KeyGroups, LIMIT, Result, checked};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{
    Expr, ExprTrait, JoinType, Order, Query, SelectStatement, UnionType,
    extension::postgres::PgFunc,
};
use sqlx::{PgConnection, postgres::PgRow};
type Rows<'a, T> = std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<T>> + Send + 'a>>;
fn set(col: (&'static str, &'static str), ids: &[String]) -> Expr {
    Expr::col(col).eq(PgFunc::any(
        Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
    ))
}
fn source(schema: &'static str, table: &'static str, filter: Expr) -> SelectStatement {
    Query::select()
        .column(("t", "id"))
        .from_as((schema, table), "t")
        .and_where(filter)
        .take()
}
async fn ids(db: &mut PgConnection, mut q: SelectStatement) -> Result<Vec<String>> {
    q.order_by(("t", "id"), Order::Asc).limit(LIMIT as u64 + 1);
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from_subquery(q, "keys")
            .order_by("id", Order::Asc),
    );
    let rows: Vec<String> = checked(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)?;
    rows.iter().map(|id| super::uuid(id)).collect()
}
pub(super) async fn jobs(db: &mut PgConnection, run: &str) -> Result<Vec<String>> {
    ids(
        db,
        source("public", "jobs", Expr::col("course_run_id").eq(uuid(run))),
    )
    .await
}
pub(super) async fn claims(db: &mut PgConnection, job: &str) -> Result<Vec<String>> {
    ids(
        db,
        source("public", "job_claims", Expr::col("job_id").eq(uuid(job))),
    )
    .await
}
pub(super) async fn rooms(db: &mut PgConnection, job: &str) -> Result<Vec<String>> {
    let mut q = source("public", "chat_rooms", Expr::col(("j", "id")).eq(uuid(job)));
    q.join_as(
        JoinType::InnerJoin,
        ("public", "jobs"),
        "j",
        Expr::col(("j", "id")).equals(("t", "job_id")),
    )
    .and_where(
        Expr::col(("t", "kind"))
            .cast_as("text")
            .eq("lecturer_course"),
    )
    .and_where(
        Expr::col(("t", "course_run_id"))
            .is_null()
            .or(Expr::col(("t", "course_run_id")).equals(("j", "course_run_id"))),
    );
    ids(db, q).await
}
pub(super) async fn documents(
    db: &mut PgConnection,
    jobs: &[String],
    rooms: &[String],
) -> Result<Vec<String>> {
    let job = text("scope")
        .is_in(["job_before", "job_after"])
        .and(uuid_set("job_id", jobs))
        .and(Expr::col("room_id").is_null());
    let room = text("scope")
        .eq("room")
        .and(uuid_set("room_id", rooms))
        .and(Expr::col("job_id").is_null());
    ids(db, source("public", "documents", job.or(room))).await
}
pub(super) fn versions<'a>(
    db: &'a mut PgConnection,
    docs: &[String],
) -> Rows<'a, (String, String)> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("v", "document_id")).cast_as("text"))
            .expr(Expr::col(("s", "version_id")).cast_as("text"))
            .from_as(("private", "course_submissions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("s", "version_id")),
            )
            .and_where(set(("v", "document_id"), docs)),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
async fn groups<const N: usize>(
    db: &mut PgConnection,
    branches: [SelectStatement; N],
) -> Result<[Vec<String>; N]> {
    let mut q = Query::select();
    for (index, mut branch) in branches.into_iter().enumerate() {
        branch.limit(LIMIT as u64 + 1);
        let mut part = Query::select();
        part.expr(Expr::Constant((index as i32).into()))
            .expr(text("id"))
            .from_subquery(branch, "links");
        if index == 0 {
            q = part;
        } else {
            q.union(UnionType::All, part);
        }
    }
    let (sql, args) = statement(&q);
    let mut rows = sqlx::query_as_with(sql, args).fetch(db);
    let mut grouped = KeyGroups::<N>::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        grouped.push(row?)?;
    }
    Ok(grouped.sorted())
}
pub(super) async fn course_links(db: &mut PgConnection, id: &str) -> Result<[Vec<String>; 2]> {
    let jobs = || source("public", "jobs", Expr::col("course_run_id").eq(uuid(id)));
    let claims = source(
        "public",
        "job_claims",
        Expr::col("job_id").in_subquery(jobs()),
    );
    let course = || Expr::col("course_run_id").eq(uuid(id));
    let staff = text("kind")
        .eq("lecturer_course")
        .and(Expr::col("job_id").in_subquery(jobs()))
        .and(Expr::col("course_run_id").is_null().or(course()));
    let members = text("kind")
        .eq("participant_course")
        .and(course())
        .and(Expr::col("job_id").is_null());
    groups(
        db,
        [claims, source("public", "chat_rooms", staff.or(members))],
    )
    .await
}
pub(super) async fn job_links(
    db: &mut PgConnection,
    id: &str,
    claims: &[String],
    rooms: &[String],
) -> Result<[Vec<String>; 5]> {
    let owned = || source("public", "job_claims", Expr::col("job_id").eq(uuid(id)));
    let subs = Expr::col("job_id")
        .eq(uuid(id))
        .and(Expr::col("original_claim_id").in_subquery(owned()))
        .and(
            Expr::col("accepted_claim_id")
                .is_null()
                .or(Expr::col("accepted_claim_id").in_subquery(owned())),
        );
    let repl = uuid_set("original_claim_id", claims).and(
        Expr::col("replacement_claim_id")
            .is_null()
            .or(uuid_set("replacement_claim_id", claims)),
    );
    groups(
        db,
        [
            source(
                "public",
                "assignment_sessions",
                uuid_set("claim_id", claims),
            ),
            source("public", "messages", uuid_set("room_id", rooms)),
            source(
                "private",
                "assignment_withdrawals",
                uuid_set("claim_id", claims),
            ),
            source("private", "job_substitutions", subs),
            source("private", "replacement_offers", repl),
        ],
    )
    .await
}
pub(super) async fn facts(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    let mut q = Query::select();
    q.column(("r", "published"))
        .expr_as(Expr::col(("r", "archived_at")).is_not_null(), "archived")
        .from_as(("public", "course_runs"), "r")
        .and_where(Expr::col(("r", "id")).eq(uuid(id)));
    for (table, label) in [
        ("course_evaluations", "evaluations"),
        ("course_exam_results", "exam_results"),
        ("course_weighted_policies", "policy"),
        ("course_weighted_exemptions", "exemptions"),
        ("course_weighted_reviews", "reviews"),
    ] {
        q.expr_as(
            Expr::exists(
                Query::select()
                    .column("run_id")
                    .from(("private", table))
                    .and_where(Expr::col("run_id").equals(("r", "id")))
                    .take(),
            ),
            label,
        );
    }
    let jobs = || {
        source(
            "public",
            "jobs",
            Expr::col(("t", "course_run_id")).equals(("r", "id")),
        )
    };
    q.expr_as(
        Expr::exists(jobs().and_where(text("status").eq("filled")).take()),
        "filled",
    )
    .expr_as(
        Expr::exists(
            jobs()
                .inner_join(
                    ("public", "job_claims"),
                    Expr::col(("job_claims", "job_id")).equals(("t", "id")),
                )
                .take(),
        ),
        "claims",
    );
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) fn invoice_candidates<'a>(
    db: &'a mut PgConnection,
    claims: &[String],
) -> Rows<'a, PgRow> {
    let linked = |table: &'static str, column: &'static str| {
        Query::select()
            .column(column)
            .from(("public", table))
            .and_where(Expr::col(column).equals(("i", "id")))
            .take()
    };
    let items = || linked("invoice_items", "invoice_id");
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("status"), "status")
            .expr_as(Expr::col("reviewed_at").is_not_null(), "reviewed")
            .expr_as(Expr::col("reviewed_by").is_not_null(), "reviewer")
            .expr_as(Expr::col("series_approval_id").is_not_null(), "series")
            .expr_as(
                Expr::exists(items().and_where(uuid_set("claim_id", claims).not()).take()),
                "outside_scope",
            )
            .expr_as(
                Expr::exists(linked("payment_records", "invoice_id")),
                "paid",
            )
            .expr_as(
                Expr::exists(
                    linked("audit_events", "resource_id")
                        .and_where(Expr::col("action").eq("invoice.reviewed"))
                        .take(),
                ),
                "audited",
            )
            .from_as(("public", "invoices"), "i")
            .and_where(Expr::exists(
                items().and_where(uuid_set("claim_id", claims)).take(),
            )),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn invoice_docs(
    db: &mut PgConnection,
    invoices: &[String],
) -> Result<Vec<String>> {
    let other = Query::select()
        .column(("v2", "id"))
        .from_as(("public", "document_versions"), "v2")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i2",
            Expr::col(("i2", "document_version_id")).equals(("v2", "id")),
        )
        .and_where(Expr::col(("v2", "document_id")).equals(("t", "id")))
        .and_where(set(("i2", "id"), invoices).not())
        .take();
    let mut q = source("public", "documents", set(("i", "id"), invoices));
    q.distinct()
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "document_version_id")).equals(("v", "id")),
        )
        .and_where(Expr::col(("t", "scope")).cast_as("text").eq("personal"))
        .and_where(Expr::col(("t", "kind")).cast_as("text").eq("invoice"))
        .and_where(Expr::col(("t", "owner_id")).equals(("i", "user_id")))
        .and_where(Expr::col(("t", "job_id")).is_null())
        .and_where(Expr::col(("t", "room_id")).is_null())
        .and_where(Expr::exists(other).not());
    ids(db, q).await
}
