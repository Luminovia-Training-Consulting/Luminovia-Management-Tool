//! Membership access and optimistic restrictions. The two roster events
//! retain their exact installer-reviewed journal signatures.
use super::LIMIT;
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    business_activity as activity,
};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{IntoArguments, PgConnection, Result, postgres::PgRow};
pub(super) async fn people(
    db: &mut PgConnection,
    org: &str,
    manager: bool,
) -> Result<Vec<(String, String, bool)>> {
    let mut q = Query::select();
    let member = Expr::col(("m", "lecturer_id")).is_not_null();
    q.expr(Expr::col(("p", "id")).cast_as("text"))
        .column(("p", "display_name"))
        .expr(member.clone())
        .from_as(("private", "roster_people"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "roster_members"),
            "m",
            Expr::col(("m", "lecturer_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).eq(uuid(org))),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "teacher")));
    if !manager {
        q.and_where(member);
    }
    let (s, a) = statement(
        q.order_by(("p", "display_name"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn change(
    db: &mut PgConnection,
    org: &str,
    user: &str,
    remove: bool,
) -> Result<bool> {
    let query = if remove {
        activity::REVIEWED_DELETED_ROSTER_REMOVE
    } else {
        activity::REVIEWED_CREATED_ROSTER_ADD
    };
    Ok(sqlx::query(query)
        .bind(org)
        .bind(user)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn directory(
    db: &mut PgConnection,
    org: &str,
    id: Option<&str>,
) -> Result<Vec<PgRow>> {
    let mut previous = Query::select();
    previous
        .column("lecturer_id")
        .from_as(("private", "roster_claims"), "c")
        .and_where(Expr::col(("c", "organisation_id")).eq(uuid(org)))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("p", "id")));
    let mut q = Query::select();
    q.expr_as(Expr::col(("p", "id")).cast_as("text"), "id")
        .column(("p", "display_name"))
        .column(("p", "active"))
        .column(("p", "teacher"))
        .column(("b", "version"))
        .column(("b", "blocked"))
        .expr_as(Expr::exists(previous), "previous")
        .from_as(("private", "roster_people"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "roster_blocks"),
            "b",
            Expr::col(("b", "lecturer_id"))
                .equals(("p", "id"))
                .and(Expr::col(("b", "organisation_id")).eq(uuid(org))),
        );
    if let Some(id) = id {
        q.and_where(Expr::col(("p", "id")).eq(uuid(id)));
    }
    let (s, a) = statement(
        q.order_by(("p", "display_name"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn restrict(
    db: &mut PgConnection,
    org: &str,
    user: &str,
    blocked: bool,
    version: i32,
    expected: i32,
) -> Result<bool> {
    let table = ("private", "roster_restriction");
    let (s, a) = if expected == 0 {
        statement(
            Query::insert()
                .into_table(table)
                .columns(["organisation_id", "lecturer_id", "blocked", "version"])
                .values_panic([
                    uuid(org).into(),
                    uuid(user).into(),
                    Expr::val(blocked).into(),
                    Expr::val(version).into(),
                ]),
        )
    } else {
        statement(
            Query::update()
                .table(table)
                .value("blocked", blocked)
                .value("version", version)
                .and_where(Expr::col("organisation_id").eq(uuid(org)))
                .and_where(Expr::col("lecturer_id").eq(uuid(user)))
                .and_where(Expr::col("version").eq(expected)),
        )
    };
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn first(
    db: &mut PgConnection,
    ids: &[&str],
) -> super::Result<std::collections::HashMap<String, jiff::Timestamp>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("starts_at"), "starts_at")
            .from(("private", "roster_sessions"))
            .and_where(uuid_set("claim_id", ids)),
    );
    crate::invoice_repository::period::claim_starts(db, sqlx::query_with(s, a.into_arguments()))
        .await
}
