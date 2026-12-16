//! Bound placement reads and write-scope locks.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn scope(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let c = |table: &'static str, column: &'static str| Expr::col((table, column));
    let (sql, args) = statement(
        Query::select()
            .expr_as(c("s", "organisation_id").cast_as("text"), "organisation_id")
            .column(("s", "manager"))
            .column(("s", "client"))
            .column(("s", "edition"))
            .expr_as(c("s", "expires_at").cast_as("text"), "expires_at")
            .column(("c", "version"))
            .expr_as(c("c", "class_id").cast_as("text"), "class_id")
            .column(("c", "name"))
            .from_as(("private", "placement_scope"), "s")
            .join_as(
                JoinType::LeftJoin,
                ("private", "placement_current"),
                "c",
                c("c", "id").equals(("s", "id")),
            )
            .and_where(c("s", "id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn classes(db: &mut PgConnection, org: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
            .column(("c", "name"))
            .from_as(("private", "placement_classes"), "c")
            .and_where(Expr::col(("c", "organisation_id")).eq(uuid(org)))
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn peers(
    db: &mut PgConnection,
    class: &str,
    org: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("p", "id")).cast_as("text"), "id")
            .column(("p", "title"))
            .from_as(("private", "placement_peers"), "p")
            .and_where(Expr::col(("p", "class_id")).eq(uuid(class)))
            .and_where(Expr::col(("p", "organisation_id")).eq(uuid(org)))
            .order_by(("p", "title"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(100),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) enum Gate {
    Identity,
    Run,
    Company,
    Actor,
}

pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<Option<PgRow>, sqlx::Error> {
    let (view, column, strength) = match gate {
        Gate::Identity => ("placement_write_identity", "singleton", LockType::Share),
        Gate::Run => ("placement_write_run", "id", LockType::Update),
        Gate::Company => ("placement_write_company", "id", LockType::Share),
        Gate::Actor => ("placement_write_actor", "id", LockType::Share),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", view))
            .lock(strength),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
