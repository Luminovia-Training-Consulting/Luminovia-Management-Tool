//! Materialize validated plan changes in the caller's transaction.
use super::{PgConnection, ReadError, Result};
use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, IntoIden, Query, TableRef};

#[derive(Default)]
pub(super) struct Changes<'a> {
    pub resets: Vec<&'a str>,
    pub inserts: Vec<(&'a str, String)>,
    pub updates: Vec<(&'a str, String)>,
}

impl Changes<'_> {
    pub async fn save(
        self,
        db: &mut PgConnection,
        id: &str,
        expected: i32,
        next_revision: i32,
        defaults: String,
        enabled: bool,
    ) -> Result<()> {
        let Self {
            resets,
            inserts,
            updates,
        } = self;
        let defaults = Expr::val(defaults).cast_as("text").cast_as("jsonb");
        let (sql, args) = if expected == 0 {
            statement(
                Query::insert()
                    .into_table(("private", "write_delivery_plan"))
                    .columns(["course_run_id", "defaults", "overrides_enabled"])
                    .values_panic([uuid(id), defaults, Expr::val(enabled)]),
            )
        } else {
            statement(
                Query::update()
                    .table(("private", "write_delivery_plan"))
                    .value("defaults", defaults)
                    .value("overrides_enabled", enabled)
                    .value("revision", next_revision)
                    .and_where(Expr::col("course_run_id").eq(uuid(id)))
                    .and_where(Expr::col("revision").eq(expected)),
            )
        };
        let changed = sqlx::query_with(sql, args).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(ReadError::Conflict);
        }
        if !resets.is_empty() {
            let (sql, args) = statement(
                Query::delete()
                    .from_table(("private", "write_delivery_override"))
                    .and_where(uuid_set("course_session_id", &resets)),
            );
            sqlx::query_with(sql, args).execute(&mut *db).await?;
        }
        for (rows, create) in [(inserts, true), (updates, false)] {
            if rows.is_empty() {
                continue;
            }
            let n = rows.len();
            // The paired arrays always have equal length. PostgreSQL expands
            // both in lockstep, retaining two parameters for the entire batch.
            let (keys, contents): (Vec<_>, Vec<_>) = rows
                .into_iter()
                .map(|(id, body)| (id.to_owned(), body))
                .unzip();
            let expand = |values: Vec<String>, kind: &'static str| {
                let item: Expr = Func::cust("unnest").arg(Expr::val(values)).into();
                item.cast_as(kind)
            };
            let source = Query::select()
                .expr_as(expand(keys, "uuid"), "id")
                .expr_as(expand(contents, "jsonb"), "body")
                .to_owned();
            let table = ("private", "write_delivery_override");
            let (sql, args) = if create {
                let mut insert = Query::insert();
                insert
                    .into_table(table)
                    .columns(["course_session_id", "config"])
                    .select_from(source)
                    .map_err(|_| ReadError::Invalid)?;
                statement(&insert)
            } else {
                statement(
                    Query::update()
                        .table(table)
                        .value("config", Expr::col(("x", "body")))
                        .from(TableRef::SubQuery(Box::new(source), "x".into_iden()))
                        .and_where(Expr::col("course_session_id").equals(("x", "id"))),
                )
            };
            let saved = sqlx::query_with(sql, args).execute(&mut *db).await?;
            if saved.rows_affected() != n as u64 {
                return Err(ReadError::Conflict);
            }
        }
        Ok(())
    }
}
