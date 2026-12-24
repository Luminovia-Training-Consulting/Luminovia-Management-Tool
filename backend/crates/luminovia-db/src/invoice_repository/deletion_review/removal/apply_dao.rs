//! Delete only through a permission-checked removal view. Compare the same
//! compound key on the base table afterwards, including cascaded rows.
use super::*;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Keyword, Query, extension::postgres::PgFunc};
use sqlx::Connection;

pub(super) struct Target {
    base: (String, String),
    view: String,
    columns: Vec<String>,
    ids: Vec<String>,
}
fn view_name(view: &str) -> Result<String> {
    let id = view
        .strip_prefix("private.removal_")
        .and_then(|id| id.parse::<u32>().ok())
        .filter(|id| *id != 0)
        .ok_or(DENIED)?;
    let name = format!("removal_{id}");
    if view != format!("private.{name}") {
        return Err(DENIED);
    }
    Ok(name)
}
impl Target {
    pub(super) fn new(
        catalog: &Catalog,
        table: &str,
        view: String,
        ids: Vec<String>,
    ) -> Result<Self> {
        let columns = catalog
            .key_columns(table)?
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let (schema, name) = table.split_once('.').ok_or(DENIED)?;
        Ok(Self {
            base: (schema.into(), name.into()),
            view: view_name(&view)?,
            columns,
            ids,
        })
    }
    pub(super) fn keys(&self) -> &[String] {
        &self.ids
    }
    fn selected(&self) -> Expr {
        let record = Func::cust("row").args(self.columns.iter().cloned().map(Expr::col));
        Expr::from(record)
            .cast_as("text")
            .eq(PgFunc::any(Expr::val(self.ids.clone()).cast_as("text[]")))
    }
    pub(super) async fn unlink(&self, db: &mut PgConnection) -> Result<()> {
        if self.base.0 != "public" || self.base.1 != "documents" {
            return Err(DENIED);
        }
        let (sql, args) = statement(
            Query::update()
                .table(("private", self.view.clone()))
                .value("current_version_id", Expr::Keyword(Keyword::Null))
                .and_where(self.selected())
                .and_where(Expr::col("current_version_id").is_not_null()),
        );
        sqlx::query_with(sql, args)
            .persistent(false)
            .execute(db)
            .await?;
        Ok(())
    }
    pub(super) async fn remove(&self, db: &mut PgConnection) -> Result<bool> {
        // A retry only makes sense inside the worker's outer transaction.
        if !db.is_in_transaction() {
            return Err(DENIED);
        }
        let (sql, args) = statement(
            Query::delete()
                .from_table(("private", self.view.clone()))
                .and_where(self.selected()),
        );
        let mut savepoint = db.begin().await?;
        match sqlx::query_with(sql, args)
            .persistent(false)
            .execute(&mut *savepoint)
            .await
        {
            Ok(rows) if rows.rows_affected() <= self.ids.len() as u64 => {
                savepoint.commit().await?;
                Ok(true)
            }
            Ok(_) => Err(CHANGED),
            Err(e)
                if e.as_database_error()
                    .is_some_and(|d| d.is_foreign_key_violation()) =>
            {
                savepoint.rollback().await?;
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }
    pub(super) async fn ensure_absent(&self, db: &mut PgConnection) -> Result<()> {
        let (sql, args) = statement(
            Query::select()
                .expr(Expr::Constant(1.into()))
                .from(self.base.clone())
                .and_where(self.selected())
                .limit(1),
        );
        if sqlx::query_with(sql, args)
            .persistent(false)
            .fetch_optional(db)
            .await?
            .is_some()
        {
            return Err(CHANGED);
        }
        Ok(())
    }
}
#[test]
fn view_names_are_canonical_nonzero_oids() {
    assert_eq!(view_name("private.removal_91").unwrap(), "removal_91");
    for name in [
        "public.removal_91",
        "private.removal_0",
        "private.removal_01",
        "private.removal_91;",
        "private.removal_4294967296",
    ] {
        assert!(view_name(name).is_err());
    }
}
