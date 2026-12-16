use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn origin_rights(
    db: &mut PgConnection,
    company: Option<&str>,
) -> Result<(bool, bool), Error> {
    let grants = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(
            Expr::col("permission")
                .is_in(["courses.manage", "jobs.manage"].map(|name| Expr::Constant(name.into()))),
        )
        .take();
    let memberships = Query::select()
        .column("organisation_id")
        .from(("private", "dashboard_memberships"))
        .and_where(
            Expr::col("organisation_id").eq(Expr::val(company.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid")),
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::exists(grants))
            .expr(Expr::exists(memberships)),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
