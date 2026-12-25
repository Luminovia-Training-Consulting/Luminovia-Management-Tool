use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["companies", "courses", "jobs", "management"])
            .from(("private", "plan_cat_actor")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn importer(
    db: &mut PgConnection,
    with_offer: bool,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .column("actor")
        .from(("private", "plan_cat_actor"))
        .and_where(Expr::col("management").eq(true))
        .and_where(Expr::col("courses").eq(true))
        .take();
    if with_offer {
        q.and_where(Expr::col("jobs").eq(true));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn commissioned(
    db: &mut PgConnection,
) -> Result<Option<(i32, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("terms_version")
            .expr(text("delivery_type"))
            .from(("private", "plan_cat_job"))
            .and_where(Expr::col("commissioned").eq(true)),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lecturers(
    db: &mut PgConnection,
    name: &str,
    account: Option<&str>,
) -> Result<Vec<String>, sqlx::Error> {
    let mut q = Query::select()
        .expr(text("id"))
        .from(("private", "plan_cat_lecturers"))
        .and_where(
            Expr::from(Func::cust("pg_catalog.btrim").arg(Expr::col("display_name"))).eq(name),
        )
        .take();
    if let Some(key) = account {
        q.and_where(Expr::col("id").eq(uuid(key)));
    }
    let (sql, args) = statement(q.order_by("id", Order::Asc).limit(2).lock(LockType::Share));
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
// Separate select levels preserve an exclusive run lock and shared locks on the linked rows.
pub(super) async fn recorded_run(
    db: &mut PgConnection,
    run: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let locked = Query::select()
        .columns([
            "template_id",
            "delivery_type",
            "time_zone",
            "venue",
            "published",
        ])
        .from(("private", "plan_cat_runs"))
        .and_where(Expr::col("id").eq(uuid(run)))
        .lock(LockType::Update)
        .take();
    let (sql, args) = statement(
        Query::select()
            .columns([
                ("r", "delivery_type"),
                ("r", "time_zone"),
                ("r", "venue"),
                ("r", "published"),
                ("t", "title"),
                ("t", "description"),
                ("plan_cat_company", "name"),
            ])
            .from_subquery(locked, "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .cross_join(("private", "plan_cat_company"))
            .lock_with_tables(LockType::Share, ["t", "plan_cat_company"]),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) struct Receipt<'a> {
    pub request: &'a str,
    pub digest: &'a [u8],
    pub template: Option<&'a str>,
    pub run: Option<&'a str>,
    pub job: Option<&'a str>,
    pub published: bool,
}
pub(super) async fn receipt(db: &mut PgConnection, item: Receipt<'_>) -> Result<(), sqlx::Error> {
    let table = if item.job.is_some() {
        "plan_cat_receipts"
    } else {
        "plan_cat_draft_receipts"
    };
    let optional = |v: Option<&str>| {
        Expr::val(v.map(str::to_owned))
            .cast_as("text")
            .cast_as("uuid")
    };
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns([
                "actor_id",
                "request_id",
                "request_digest",
                "template_id",
                "course_run_id",
                "job_id",
                "published",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(item.request),
                Expr::val(item.digest.to_vec()),
                optional(item.template),
                optional(item.run),
                optional(item.job),
                Expr::val(item.published),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn uploads(
    db: &mut PgConnection,
    versions: &[String],
) -> Result<Vec<PgRow>, sqlx::Error> {
    // Lock documents in a stable order before inspecting the associated clean version.
    let locked = Query::select()
        .columns(["id", "current_version_id", "client_id", "uploaded_by"])
        .from(("private", "plan_cat_uploads"))
        .and_where(Expr::col("scope").eq("personal"))
        .and_where(uuid_set("current_version_id", versions))
        .order_by("id", Order::Asc)
        .lock(LockType::Update)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("d", "id")).cast_as("text"), "id")
            .expr_as(
                Expr::col(("d", "current_version_id")).cast_as("text"),
                "current_version_id",
            )
            .expr_as(
                Expr::col(("d", "client_id")).cast_as("text"),
                "document_key",
            )
            .expr_as(
                Expr::col(("d", "uploaded_by")).eq(crate::invoice_repository::builder::auth_uid()),
                "own",
            )
            .expr_as(Expr::col(("v", "client_id")).cast_as("text"), "client_id")
            .columns([
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "sha256"),
                ("v", "size_bytes"),
            ])
            .expr_as(Expr::col(("s", "id")).is_not_null(), "staged")
            .from_subquery(locked, "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("d", "current_version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "plan_cat_staged"),
                "s",
                Expr::col(("s", "id")).equals(("v", "id")),
            )
            .order_by(("d", "id"), Order::Asc)
            .lock_with_tables(LockType::Share, ["v"]),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
