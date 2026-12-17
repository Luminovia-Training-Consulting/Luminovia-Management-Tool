use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{Error, PgConnection};

fn permission_query() -> SelectStatement {
    Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.gross.read".into())))
        .to_owned()
}

fn slots_query(at: &str) -> SelectStatement {
    Query::select()
        .column("claim_id")
        .from(("private", "grant_edit_slots"))
        .and_where(
            Expr::col("ends_at").gt(Expr::val(at.to_owned())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .limit(1)
        .to_owned()
}

fn sent_query() -> SelectStatement {
    Query::select()
        .expr_as(builder::text("created_at"), "created_at")
        .from(("private", "grant_place_pending"))
        .and_where(Expr::col("status").eq(Expr::Constant("sent".into())))
        .and_where(Expr::col("requested_role").eq(Expr::Constant("participant".into())))
        .to_owned()
}

fn expiry_query() -> SelectStatement {
    let membership = Query::select()
        .column("link_request_id")
        .from(("private", "grant_place_membership"))
        .to_owned();
    Query::select()
        .expr_as(builder::text("expires_at"), "expires_at")
        .from(("private", "grant_place_links"))
        .and_where(Expr::col("id").in_subquery(membership))
        .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
        .to_owned()
}

pub(super) async fn finance_permission(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = builder::statement(&permission_query());
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn future_slot(db: &mut PgConnection, at: &str) -> Result<bool, Error> {
    let (sql, args) = builder::statement(&slots_query(at));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn sent(db: &mut PgConnection) -> Result<Option<String>, Error> {
    let (sql, args) = builder::statement(&sent_query());
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn expiry(db: &mut PgConnection) -> Result<Option<String>, Error> {
    let (sql, args) = builder::statement(&expiry_query());
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn create_link(
    db: &mut PgConnection,
    org: &str,
    code: &str,
    user: &str,
    expires: &str,
    request: String,
) -> Result<String, Error> {
    let query = Query::insert()
        .into_table(("private", "grant_place_links"))
        .columns([
            "organisation_id",
            "requested_by",
            "request_id",
            "luminovia_user_id",
            "target_user_id",
            "status",
            "expires_at",
        ])
        .values_panic([
            builder::uuid(org),
            Func::cust("auth.uid").into(),
            builder::uuid(&request),
            Expr::val(code.to_owned()),
            builder::uuid(user),
            Expr::Constant("pending".into()),
            Expr::val(expires.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning(sea_query::Query::returning().expr(builder::text("id")))
        .to_owned();
    let (sql, args) = builder::statement(&query);
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn lock_active_membership(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .column(("m", "user_id"))
            .from_as(("private", "grant_edit_memberships"), "m")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "grant_edit_companies"),
                "c",
                Expr::col(("c", "id")).equals(("m", "organisation_id")),
            )
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .order_by(("c", "id"), sea_query::Order::Asc)
            .limit(1)
            .lock_with_tables(sea_query::LockType::Share, ["m", "c"]),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_cutoff_is_bound_as_timestamp() {
        let cutoff = "2026-12-16T12:00:00Z";
        let (sql, _) = builder::statement(&slots_query(cutoff));
        assert!(!sql.0.contains(cutoff));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("timestamptz"));
        assert!(sql.0.contains("LIMIT"));
    }
}
