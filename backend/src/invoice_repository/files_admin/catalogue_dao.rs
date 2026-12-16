use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    period::Cursor,
};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn columns() -> SelectStatement {
    let mut q = Query::select()
        .columns([
            "scope",
            "kind",
            "original_name",
            "mime_type",
            "size_bytes",
            "status",
        ])
        .take();
    for name in [
        "id",
        "owner_id",
        "uploaded_by",
        "room_id",
        "job_id",
        "current_version_id",
        "created_at",
    ] {
        q.expr_as(text(name), name);
    }
    q
}
pub(super) struct Filters {
    pub owner: Option<String>,
    pub kind: Option<String>,
    pub job: Option<String>,
}
pub(super) struct Search {
    pub name: Option<String>,
    pub tag: String,
    pub folder: Option<String>,
}
pub(super) async fn page(
    db: &mut PgConnection,
    cursor: &Cursor,
    filters: Filters,
    search: Option<Search>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = columns();
    let limit = cursor.limit as u64 + u64::from(search.is_some());
    if let Some(search) = search {
        q.expr_as(text("client_id"), "client_id")
            .columns([
                "message_only",
                "personal_tags",
                "personal_folder",
                "personal_version",
            ])
            .from_as(("private", "filing_search"), "d");
        if let Some(name) = search.name {
            q.and_where(
                Expr::from(
                    Func::cust("strpos")
                        .arg(Func::lower(Expr::col("original_name")))
                        .arg(name),
                )
                .gt(0),
            );
        }
        if !search.tag.is_empty() {
            let matches = Query::select()
                .expr(Expr::val(true))
                .from_function(Func::cust("unnest").arg(Expr::col("personal_tags")), "tag")
                .and_where(Expr::from(Func::lower(Expr::col("tag"))).eq(search.tag))
                .take();
            q.and_where(Expr::exists(matches));
        }
        if let Some(folder) = search.folder {
            let same = Expr::from(Func::lower(Expr::col("personal_folder"))).eq(folder.clone());
            q.and_where(if folder.is_empty() {
                same.or(Expr::col("personal_folder").is_null())
            } else {
                same
            });
        }
    } else {
        q.from_as(("private", "filing_catalog"), "d");
    }
    if let Some(owner) = filters.owner {
        q.and_where(Expr::col("owner_id").eq(uuid(&owner)));
    }
    if let Some(kind) = filters.kind {
        q.and_where(Expr::col("kind").eq(kind));
    }
    if let Some(job) = filters.job {
        q.and_where(Expr::col("job_id").eq(uuid(&job)));
    }
    if let (Some(at), Some(key)) = (&cursor.at, &cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col(("d", "created_at")), Expr::col(("d", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                    uuid(key),
                ],
            )),
        );
    }
    let (sql, args) = statement(
        q.order_by(("d", "created_at"), Order::Desc)
            .order_by(("d", "id"), Order::Desc)
            .limit(limit),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn documents(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        columns()
            .from_as(("private", "filing_catalog"), "d")
            .and_where(uuid_set("id", keys))
            .order_by(("d", "id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn retry(
    db: &mut PgConnection,
    owner: &str,
    client: &str,
    scope: &str,
) -> Result<Vec<Option<String>>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("current_version_id"))
            .from(("private", "filing_catalog"))
            .and_where(Expr::col("owner_id").eq(Func::cust("auth.uid")))
            .and_where(Expr::col("owner_id").eq(uuid(owner)))
            .and_where(Expr::col("client_id").eq(uuid(client)))
            .and_where(Expr::col("scope").eq(scope))
            .and_where(Expr::col("kind").eq("material"))
            .and_where(Expr::col("status").eq("clean"))
            .limit(2),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
