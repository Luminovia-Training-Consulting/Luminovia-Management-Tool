//! Organisation and personal contract projections. Keep page cursors on the
//! original timestamp and UUID columns, even when returning their text forms.
use super::LIMIT;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, Result, postgres::PgRow};
fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}
fn stamp(value: Option<String>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

pub(super) async fn statuses(db: &mut PgConnection, companies: &[String]) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("organisation_id"), "organisation_id")
            .column(("c", "time_zone"))
            .column(("f", "shared_with_company"))
            .column(("f", "scanner_version"))
            .column(("f", "approved"))
            .expr_as(
                Expr::col(("f", "valid_until")).cast_as("text"),
                "valid_until",
            )
            .from_as(("private", "framework_status"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "framework_companies"),
                "c",
                Expr::col(("f", "organisation_id")).equals(("c", "id")),
            )
            .and_where(uuid_set("organisation_id", companies))
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn companies(
    db: &mut PgConnection,
    filter: Option<&[String]>,
) -> Result<Vec<(String, String)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("name")
        .from(("private", "framework_companies"))
        .and_where(Expr::col("listed"));
    if let Some(keys) = filter {
        q.and_where(uuid_set("id", keys));
    }
    let (s, a) = statement(
        q.order_by("name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn dossier(db: &mut PgConnection, id: &str) -> Result<Option<(String, bool)>> {
    let (s, a) = statement(
        Query::select()
            .columns(["time_zone", "reviewer"])
            .from(("private", "framework_companies"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("dossier")),
    );
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn files(
    db: &mut PgConnection,
    id: &str,
    cursor: Option<(&str, &str)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .column("original_name")
        .expr_as(text("created_at"), "created_at")
        .columns(["shared_with_company", "scanner_version", "approved"])
        .expr_as(text("valid_until"), "valid_until")
        .from(("private", "framework_files"))
        .and_where(Expr::col("organisation_id").eq(uuid(id)));
    if let Some((at, last)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")])
                .lt(Expr::tuple([stamp(Some(at.to_owned())), uuid(last)])),
        );
    }
    let (s, a) = statement(
        q.order_by(("framework_files", "created_at"), Order::Desc)
            .order_by(("framework_files", "id"), Order::Desc)
            .limit(64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn document(db: &mut PgConnection, id: &str, doc: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .columns(["scanner_version", "approved"])
            .expr_as(text("valid_until"), "valid_until")
            .from(("private", "framework_files"))
            .and_where(Expr::col("organisation_id").eq(uuid(id)))
            .and_where(Expr::col("id").eq(uuid(doc))),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn decide(
    db: &mut PgConnection,
    doc: &str,
    approved: bool,
    until: Option<&str>,
    existing: bool,
) -> Result<bool> {
    let until = Expr::val(until.map(str::to_owned))
        .cast_as("text")
        .cast_as("date");
    let table = ("private", "framework_decisions");
    let (s, a) = if existing {
        statement(
            Query::update()
                .table(table)
                .value("approved", approved)
                .value("valid_until", until)
                .and_where(Expr::col("document_id").eq(uuid(doc))),
        )
    } else {
        statement(
            Query::insert()
                .into_table(table)
                .columns(["document_id", "approved", "valid_until"])
                .values_panic([uuid(doc), Expr::val(approved), until]),
        )
    };
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
const MAX_OFFSET: i64 = 100_000;

fn people_query(id: Option<&str>, limit: i64, offset: i64) -> Option<sea_query::SelectStatement> {
    if offset < 0 || limit <= 0 || offset > MAX_OFFSET {
        return None;
    }
    let mut q = Query::select();
    q.expr(text("id"))
        .column("display_name")
        .from(("private", "commercial_accounts"));
    if let Some(id) = id {
        q.and_where(Expr::col("id").eq(uuid(id)));
    }
    Some(
        q.order_by("display_name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(limit as u64)
            .offset(offset as u64)
            .take(),
    )
}
pub(super) async fn people(
    db: &mut PgConnection,
    id: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<(String, String)>> {
    let Some(q) = people_query(id, limit, offset) else {
        return Ok(Vec::new());
    };
    let (s, a) = statement(&q);
    sqlx::query_as_with(s, a).fetch_all(db).await
}
fn contracts_query(
    all: bool,
    user: Option<&str>,
    limit: i64,
    offset: i64,
) -> Option<sea_query::SelectStatement> {
    if offset < 0 || limit <= 0 || offset > MAX_OFFSET {
        return None;
    }
    let mut q = Query::select();
    for field in [
        "id",
        "user_id",
        "kind",
        "parent_contract_id",
        "status",
        "effective_from",
        "expires_at",
        "document_version_id",
        "document_id",
        "acknowledged_at",
        "created_at",
    ] {
        q.expr_as(text(field), field);
    }
    q.columns(["user_name", "title", "version"])
        .expr_as(Expr::col("document_sha256"), "sha256")
        .from_as(("private", "commercial_contracts"), "c");
    if !all {
        q.and_where(Expr::col("user_id").eq(actor()));
    }
    if let Some(id) = user {
        q.and_where(Expr::col("user_id").eq(uuid(id)));
    }
    Some(
        q.order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "version"), Order::Desc)
            .order_by(("c", "id"), Order::Asc)
            .limit(limit as u64)
            .offset(offset as u64)
            .take(),
    )
}
pub(super) async fn contracts(
    db: &mut PgConnection,
    all: bool,
    user: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<PgRow>> {
    let Some(q) = contracts_query(all, user, limit, offset) else {
        return Ok(Vec::new());
    };
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn version(db: &mut PgConnection, id: &str, digest: &str) -> Result<Option<i32>> {
    let (s, a) = statement(
        Query::select()
            .column("version")
            .from(("private", "commercial_contracts"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("user_id").eq(actor()))
            .and_where(Expr::col("document_version_id").is_not_null())
            .and_where(Expr::col("document_sha256").eq(digest.to_owned())),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn receipts(
    db: &mut PgConnection,
    client: &str,
    id: &str,
) -> Result<Vec<(String, String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("contract_id"))
            .column("document_sha256")
            .from(("private", "commercial_receipts"))
            .and_where(
                Expr::col("client_id")
                    .eq(uuid(client))
                    .or(Expr::col("contract_id").eq(uuid(id))),
            ),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn acknowledge(
    db: &mut PgConnection,
    id: &str,
    client: &str,
    digest: String,
) -> Result<String> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "commercial_receipts"))
            .columns(["user_id", "contract_id", "client_id", "document_sha256"])
            .values_panic([actor(), uuid(id), uuid(client), Expr::val(digest)])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
pub(super) struct Contract<'a> {
    pub user: &'a str,
    pub status: &'a str,
    pub from: String,
    pub until: Option<String>,
    pub version: i32,
    pub name: &'a str,
    pub kind: &'a str,
    pub parent: Option<String>,
    pub document: &'a str,
    pub sha: String,
    pub client: &'a str,
}
pub(super) async fn register(db: &mut PgConnection, c: Contract<'_>) -> Result<String> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "contract_versions"))
            .columns([
                "user_id",
                "status",
                "effective_from",
                "expires_at",
                "version",
                "title",
                "kind",
                "parent_contract_id",
                "document_version_id",
                "document_sha256",
                "registered_by",
                "client_id",
            ])
            .values_panic([
                uuid(c.user),
                Expr::val(c.status.to_owned()),
                stamp(Some(c.from)),
                stamp(c.until),
                Expr::val(c.version),
                Expr::val(c.name.to_owned()),
                Expr::val(c.kind.to_owned()),
                Expr::val(c.parent).cast_as("text").cast_as("uuid"),
                uuid(c.document),
                Expr::val(c.sha),
                actor(),
                uuid(c.client),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}

#[cfg(test)]
#[test]
fn people_and_contracts_queries_enforce_offset_bounds() {
    let user = "00000000-0000-4000-8000-000000000001";
    assert!(people_query(None, 25, 0).is_some());
    assert!(people_query(None, 25, MAX_OFFSET).is_some());
    assert!(people_query(None, 25, MAX_OFFSET + 1).is_none());
    assert!(people_query(None, 25, -1).is_none());
    assert!(people_query(None, 0, 0).is_none());
    assert!(contracts_query(false, Some(user), 25, 0).is_some());
    assert!(contracts_query(false, Some(user), 25, MAX_OFFSET).is_some());
    assert!(contracts_query(false, Some(user), 25, MAX_OFFSET + 1).is_none());
    assert!(contracts_query(false, Some(user), 25, -1).is_none());
    assert!(contracts_query(false, Some(user), 0, 0).is_none());
}
