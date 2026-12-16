//! Fixed permission-scoped reads for deletion review.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

pub(super) async fn member(db: &mut PgConnection, org: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column(("o", "id"))
            .from_as(("public", "organisations"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("public", "client_organisation_memberships"),
                "m",
                Expr::col(("m", "organisation_id"))
                    .equals(("o", "id"))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "r",
                Expr::col(("r", "user_id")).equals(("m", "user_id")),
            )
            .and_where(Expr::col(("r", "role")).eq(Expr::Constant("client".into())))
            .and_where(Expr::col(("m", "user_id")).eq(Func::cust("auth.uid")))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(Expr::col(("o", "id")).eq(uuid(org))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn course_run(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<(String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column(("t", "title"))
            .expr(Expr::col(("r", "organisation_id")).cast_as("text"))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("r", "id")).eq(uuid(id))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn actor(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let installation = Query::select()
        .expr(Expr::Constant(1.into()))
        .from(("private", "installation_identity"))
        .and_where(Expr::col("edition").eq(Expr::Constant("internal".into())))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("r", "role")).cast_as("text"))
            .expr(Expr::col(("p", "permission")).cast_as("text"))
            .from_as(("public", "profiles"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "r",
                Expr::col(("r", "user_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("a", "id")).eq(Func::cust("auth.uid")))
            .and_where(Expr::col(("a", "active")))
            .and_where(Expr::exists(installation)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn owned(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let table = match kind {
        "personal_event" => "personal_events",
        "availability" => "lecturer_availability",
        _ => return Err(super::DENIED),
    };
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("public", table))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("user_id").eq(Func::cust("auth.uid"))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn label(
    db: &mut PgConnection,
    kind: &str,
    id: &str,
) -> Result<Option<Option<String>>> {
    let (schema, table, label) = match kind {
        "topic" => ("public", "topics", Some("label_de")),
        "global_event" => ("public", "global_events", None),
        "announcement" => ("private", "portal_announcements", None),
        _ => return Err(super::DENIED),
    };
    let label = match label {
        Some(column) => Expr::col(column).cast_as("text"),
        None => Expr::Constant(sea_query::Value::String(None)).cast_as("text"),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(label)
            .from((schema, table))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
