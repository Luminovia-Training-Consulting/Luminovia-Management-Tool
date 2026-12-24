//! Read projections used by job edits on the caller's connection.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) struct Rows(SelectStatement);

impl Rows {
    pub(super) async fn all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_all(db).await
    }

    pub(super) async fn required(self, db: &mut PgConnection) -> Result<PgRow, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_one(db).await
    }
}

pub(super) fn topics(key: &str) -> Rows {
    Rows(
        Query::select()
            .expr(text("topic_id"))
            .from(("private", "lifecycle_subjects"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .limit(50001)
            .to_owned(),
    )
}

pub(super) fn slots(key: &str) -> Rows {
    Rows(
        Query::select()
            .expr(text("id"))
            .expr(text("course_session_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "lifecycle_slots"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .limit(50001)
            .to_owned(),
    )
}

pub(super) fn previous(key: &str) -> Rows {
    Rows(
        Query::select()
            .column("published")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr(text("template_id"))
            .column("time_zone")
            .from(("private", "lifecycle_runs"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .to_owned(),
    )
}

pub(super) async fn needs_defaults(db: &mut PgConnection, key: &str) -> Result<bool, Error> {
    let details = Query::select()
        .expr(Expr::col("job_id"))
        .from(("private", "dispatch_write_details"))
        .and_where(Expr::col(("dispatch_write_details", "job_id")).equals(("dispatch_scope", "id")))
        .to_owned();
    let scope = Query::select()
        .expr(Expr::col(("dispatch_scope", "id")))
        .from(("private", "dispatch_scope"))
        .join(
            JoinType::InnerJoin,
            ("private", "lifecycle_defaults"),
            Expr::col(("dispatch_scope", "organisation_id"))
                .equals(("lifecycle_defaults", "organisation_id")),
        )
        .and_where(Expr::col(("dispatch_scope", "id")).eq(uuid(key)))
        .and_where(Expr::col(("dispatch_scope", "active")))
        .and_where(Expr::not_exists(details))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(scope)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
