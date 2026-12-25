//! All projections use caller permissions and a scope rebuilt in this transaction.
use super::selector_dao::predicate;
use super::*;
use crate::invoice_repository::builder::{statement, uuid_set};
use futures_core::Stream;
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, TableRef};
use sqlx::postgres::PgRow;
use std::pin::Pin;
type Rows<'a, T> = Pin<Box<dyn Stream<Item = sqlx::Result<T>> + Send + 'a>>;

pub(super) fn relation(table: &str) -> Result<(String, String)> {
    catalog::table(table)?;
    let (schema, name) = table.split_once('.').ok_or(INVALID)?;
    Ok((schema.to_owned(), name.to_owned()))
}
fn select(table: &str, filter: &str) -> Result<SelectStatement> {
    Ok(Query::select()
        .from_as(relation(table)?, "x")
        .and_where(predicate(filter)?)
        .take())
}
fn key(columns: &[(String, bool)]) -> Expr {
    Expr::from(Func::cust("row").args(columns.iter().map(|(key, _)| Expr::col(("x", key.clone())))))
        .cast_as("text")
}
pub(super) async fn record_keys(
    db: &mut PgConnection,
    c: &Catalog,
    table: &str,
    filter: &str,
    quoted: bool,
) -> Result<Vec<String>> {
    let mut q = select(table, filter)?;
    let record = key(c.key_columns(table)?);
    if quoted {
        q.expr(Func::cust("pg_catalog.quote_literal").arg(record.clone()))
            .order_by_expr(record, Order::Asc);
    } else {
        q.expr(record);
    }
    let (sql, args) = statement(q.limit(LIMIT as u64 + 1));
    checked(
        sqlx::query_scalar_with(sql, args)
            .persistent(false)
            .fetch_all(db)
            .await?,
    )
}
pub(super) fn frozen<'a>(
    db: &'a mut PgConnection,
    batch: &[(String, String, &String)],
) -> Result<Rows<'a, PgRow>> {
    let mut all = Query::select();
    for (i, (table, filter, column)) in batch.iter().enumerate() {
        let mut branch = select(table, filter)?;
        branch
            .expr(Expr::val(i as i32))
            .expr(Expr::col(("x", (*column).clone())).cast_as("text"))
            .limit(LIMIT as u64 + 1);
        // Keep each LIMIT inside its own subquery, including the first arm.
        let arm = Query::select()
            .column(sea_query::Asterisk)
            .from_subquery(branch, "f")
            .take();
        if i == 0 {
            all = arm;
        } else {
            all.union(sea_query::UnionType::All, arm);
        }
    }
    let (sql, args) = statement(&all);
    Ok(sqlx::query_with(sql, args).persistent(false).fetch(db))
}
pub(super) async fn uploads(db: &mut PgConnection, scope: &Scope) -> Result<u64> {
    let Some(filter) = scope.selector("public.documents") else {
        return Ok(0);
    };
    let mut q = select("public.documents", &filter)?;
    let cutoff = (jiff::Timestamp::now() - jiff::SignedDuration::from_secs(900)).to_string();
    let (sql, args) = statement(
        q.expr(Expr::val(1))
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_upload_leases"),
                "l",
                Expr::col(("x", "id")).equals(("l", "document_id")),
            )
            .and_where(
                Expr::col(("l", "created_at"))
                    .gt(Expr::val(cutoff).cast_as("text").cast_as("timestamptz")),
            )
            .limit(1),
    );
    Ok(u64::from(
        sqlx::query_with(sql, args)
            .persistent(false)
            .fetch_optional(db)
            .await?
            .is_some(),
    ))
}
pub(super) fn documents<'a>(db: &'a mut PgConnection, scope: &Scope) -> Result<Rows<'a, String>> {
    let filter = scope.selector("public.documents").ok_or(CHANGED)?;
    let mut q = select("public.documents", &filter)?;
    let (sql, args) = statement(
        q.expr(Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col("x"))).cast_as("text"))
            .limit(LIMIT as u64 + 1),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .persistent(false)
        .fetch(db))
}
pub(super) async fn paths(
    db: &mut PgConnection,
    scope: &Scope,
    limit: usize,
) -> Result<Vec<String>> {
    let Some(filter) = scope.selector("public.document_versions") else {
        return Ok(vec![]);
    };
    let mut q = select("public.document_versions", &filter)?;
    let (sql, args) = statement(
        q.column(("x", "object_path"))
            .order_by(("x", "id"), Order::Asc)
            .limit(limit as u64 + 1),
    );
    let paths: Vec<String> = sqlx::query_scalar_with(sql, args)
        .persistent(false)
        .fetch_all(db)
        .await?;
    if paths.len() > limit {
        return Err(ReadError::TooLarge);
    }
    Ok(paths)
}
pub(super) async fn mark_documents(db: &mut PgConnection, scope: &Scope) -> Result<()> {
    let Some(filter) = scope.selector("public.documents") else {
        return Ok(());
    };
    let protected = |table: &'static str| {
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("public", table),
                "r",
                Expr::col(("r", "document_version_id")).equals(("v", "id")),
            )
            .and_where(Expr::col(("v", "document_id")).equals(("x", "id")))
            .take()
    };
    let (sql, args) = statement(
        Query::update()
            .table(TableRef::from(("public", "documents")).alias("x"))
            .value(
                "deleted_at",
                Expr::val(jiff::Timestamp::now().to_string())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col(("x", "deleted_at")).is_null())
            .and_where(predicate(&filter)?)
            .and_where(Expr::exists(protected("contracts")).not())
            .and_where(Expr::exists(protected("invoices")).not()),
    );
    sqlx::query_with(sql, args)
        .persistent(false)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn cleanup_keys(
    db: &mut PgConnection,
    scope: &Scope,
    table: &'static str,
    column: &'static str,
) -> Result<Vec<String>> {
    let Some(filter) = scope.selector(table) else {
        return Ok(vec![]);
    };
    let mut q = select(table, &filter)?;
    let (sql, args) = statement(
        q.expr(Expr::col(("x", column)).cast_as("text"))
            .order_by(("x", column), Order::Asc)
            .limit(LIMIT as u64 + 1),
    );
    let keys: Vec<String> = sqlx::query_scalar_with(sql, args)
        .persistent(false)
        .fetch_all(db)
        .await?;
    checked(keys)?.iter().map(|v| uuid(v)).collect()
}
pub(super) async fn missing(
    db: &mut PgConnection,
    scope: &Scope,
    table: &'static str,
    column: &'static str,
    ids: &[String],
) -> Result<bool> {
    let mut q = Query::select()
        .expr(Expr::val(1))
        .from_as(relation(table)?, "x")
        .and_where(uuid_set(column, ids))
        .limit(1)
        .take();
    if let Some(filter) = scope.selector(table) {
        q.and_where(predicate(&filter)?.is_not(Expr::Constant(true.into())));
    }
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .persistent(false)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[derive(Clone, Copy)]
pub(super) enum Review {
    Direct,
    Other,
    Restricted,
}
impl Review {
    fn table(self, table: &str) -> Result<(String, String)> {
        relation(if matches!(self, Self::Restricted) {
            remaining::projection(table).unwrap_or(table)
        } else {
            table
        })
    }
    fn filter(self, input: &str) -> Result<Expr> {
        if matches!(self, Self::Restricted) {
            predicate(&remaining::query(input.to_owned()))
        } else {
            predicate(input)
        }
    }
    pub(super) fn digest_rows<'a>(
        self,
        db: &'a mut PgConnection,
        table: &str,
        filter: &str,
        oid: i64,
        raw: bool,
        limit: usize,
    ) -> Result<Rows<'a, PgRow>> {
        let keys = matches!(self, Self::Restricted) && remaining::projection(table).is_some();
        let source = if raw || keys {
            self.table(table)?
        } else {
            let oid = u32::try_from(oid).ok().filter(|n| *n != 0).ok_or(INVALID)?;
            let prefix = if matches!(self, Self::Other) {
                "deletion_other_digest"
            } else {
                "deletion_digest"
            };
            ("private".to_owned(), format!("{prefix}_{oid}"))
        };
        let row = if raw && !keys {
            Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col("x"))).cast_as("text")
        } else {
            Expr::col(("x", "review_hash"))
        };
        let state = if matches!(
            table,
            "private.notification_email_outbox" | "private.notification_push_outbox"
        ) {
            Expr::col(("x", "state"))
        } else {
            Expr::Keyword(sea_query::Keyword::Null)
        };
        let (sql, args) = statement(
            Query::select()
                .expr(row)
                .expr(state.cast_as("text"))
                .from_as(source, "x")
                .and_where(self.filter(filter)?)
                .limit(limit as u64 + 1),
        );
        Ok(sqlx::query_with(sql, args).persistent(false).fetch(db))
    }
    pub(super) fn reference(
        self,
        parent: &str,
        filter: &str,
        fk: &catalog::Foreign,
        covered: Option<String>,
    ) -> Result<Check> {
        if fk.columns.is_empty() {
            return Err(INVALID);
        }
        // Keep the rebuilt filter in its own relation. Textual alias replacement
        // also rewrites quoted record keys and references inside nested queries.
        let mut selected_parent = Query::select()
            .from_as(self.table(parent)?, "x")
            .and_where(self.filter(filter)?)
            .take();
        for (_, remote) in &fk.columns {
            selected_parent.column(("x", remote.clone()));
        }
        let mut exists = Query::select()
            .expr(Expr::val(1))
            .from_subquery(selected_parent, "y")
            .take();
        for (local, remote) in &fk.columns {
            exists.and_where(Expr::col(("x", local.clone())).equals(("y", remote.clone())));
        }
        let mut q = Query::select()
            .from_as(self.table(&fk.child)?, "x")
            .and_where(Expr::exists(exists))
            .take();
        if let Some(selected) = covered.as_deref() {
            let guard = self.filter(selected)?;
            q.and_where(if matches!(self, Self::Direct) {
                guard.not()
            } else {
                guard.is_not(Expr::Constant(true.into()))
            });
        }
        Ok(Check {
            query: q,
            weight: filter.len()
                + covered.as_ref().map_or(0, String::len)
                + fk.columns.len() * 128
                + 128,
        })
    }
    pub(super) fn retained(self, table: &str, filter: &str) -> Result<Option<Check>> {
        let guard = match table {
            "private.organisation_contract_files" => Expr::col(("x", "retained_at")).is_not_null(),
            "public.document_versions" => Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "organisation_contract_files"), "f")
                    .and_where(Expr::col(("f", "document_id")).equals(("x", "document_id")))
                    .and_where(Expr::col(("f", "retained_at")).is_not_null())
                    .take(),
            ),
            _ => return Ok(None),
        };
        let q = Query::select()
            .from_as(self.table(table)?, "x")
            .and_where(self.filter(filter)?)
            .and_where(guard)
            .take();
        Ok(Some(Check {
            query: q,
            weight: filter.len() + 256,
        }))
    }
}

pub(super) struct Check {
    query: SelectStatement,
    pub(super) weight: usize,
}
impl Check {
    pub(super) async fn exists(mut self, db: &mut PgConnection) -> Result<bool> {
        let (sql, args) = statement(self.query.expr(Expr::val(1)).limit(1));
        Ok(sqlx::query_with(sql, args)
            .persistent(false)
            .fetch_optional(db)
            .await?
            .is_some())
    }
}
pub(super) fn hits<'a>(db: &'a mut PgConnection, checks: &mut [(String, Check)]) -> Rows<'a, i32> {
    let mut all = Query::select();
    for (i, (_, check)) in checks.iter_mut().enumerate() {
        let q = check
            .query
            .expr(Expr::val(i as i32))
            .limit(LIMIT as u64 + 1)
            .take();
        let arm = Query::select()
            .column(sea_query::Asterisk)
            .from_subquery(q, "hits")
            .take();
        if i == 0 {
            all = arm
        } else {
            all.union(sea_query::UnionType::All, arm);
        }
    }
    let (sql, args) = statement(&all);
    sqlx::query_scalar_with(sql, args)
        .persistent(false)
        .fetch(db)
}
