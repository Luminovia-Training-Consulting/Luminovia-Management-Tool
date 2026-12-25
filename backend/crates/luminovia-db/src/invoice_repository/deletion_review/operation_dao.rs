use super::*;
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn has_incomplete(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_operations"))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("target_id").eq(uuid(id)))
            .and_where(Expr::col("status").ne("completed"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

use crate::invoice_repository::builder::text;
use sea_query::{Func, OnConflict};
pub(super) enum Authority {
    Account(i32),
    Scoped {
        mode: &'static str,
        organisation: Option<String>,
        context: Value,
    },
}
pub(super) struct NewOperation<'a> {
    pub request: &'a str,
    pub plan: &'a str,
    pub kind: &'a str,
    pub id: &'a str,
    pub scope: &'a Value,
    pub objects: String,
    pub authority: Authority,
}
pub(super) async fn record(
    db: &mut PgConnection,
    op: NewOperation<'_>,
) -> Result<sqlx::postgres::PgRow> {
    let (mode, field, value, context) = match op.authority {
        Authority::Account(rank) => ("admin", "target_rank", Expr::val(rank), json!({})),
        Authority::Scoped {
            mode,
            organisation,
            context,
        } => (
            mode,
            "organisation_id",
            Expr::val(organisation).cast_as("text").cast_as("uuid"),
            context,
        ),
    };
    let jsonb = |s: String| Expr::val(s).cast_as("text").cast_as("jsonb");
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "deletion_operations"))
            .columns([
                "actor_id",
                "request_id",
                "plan_id",
                "kind",
                "target_id",
                "scope",
                "objects",
                "authority",
                field,
                "authorization_context",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(op.request),
                uuid(op.plan),
                Expr::val(op.kind.to_owned()),
                uuid(op.id),
                jsonb(op.scope.to_string()),
                jsonb(op.objects),
                Expr::val(mode),
                value,
                jsonb(context.to_string()),
            ])
            .returning(Query::returning().exprs([
                text("id"),
                text("status"),
                Expr::col("kind"),
                text("target_id"),
            ])),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn read_committed(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(Func::cust("pg_catalog.current_setting").arg("transaction_isolation")),
    );
    let isolation: String = sqlx::query_scalar_with(sql, args).fetch_one(db).await?;
    Ok(isolation == "read committed")
}

/// Preserve bucket-major, path-minor insertion order for concurrent writers.
/// One bound path array per bucket avoids expanding every path into parameters.
pub(super) async fn fences(db: &mut PgConnection, paths: Vec<String>) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut selection = Query::select();
    for (index, bucket) in removal::storage::BUCKETS.into_iter().enumerate() {
        let part = Query::select()
            .expr(Expr::val(bucket).cast_as("text"))
            .expr(Func::cust("pg_catalog.unnest").arg(Expr::val(paths.clone()).cast_as("text[]")))
            .take();
        if index == 0 {
            selection = part;
        } else {
            selection.union(sea_query::UnionType::All, part);
        }
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "deletion_storage_fences"))
            .columns(["bucket", "path"])
            .select_from_checked(selection)
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
