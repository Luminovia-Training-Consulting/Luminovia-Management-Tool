use crate::invoice_repository::builder::{auth_uid, statement, uuid};
use sea_query::{
    Expr, ExprTrait, Func, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
use sqlx::{Error, PgConnection, postgres::PgRow};

async fn all(db: &mut PgConnection, query: &SelectStatement) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

async fn optional(db: &mut PgConnection, query: &SelectStatement) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(query);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn companies(
    db: &mut PgConnection,
    after: Option<&str>,
    active: bool,
) -> Result<Vec<PgRow>, Error> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("o", "id")).cast_as("text"), "id")
        .column(("o", "name"));
    if !active {
        let row_json = Expr::from(Func::cust("to_jsonb").arg(Expr::col("o")));
        query
            .columns([
                ("o", "country"),
                ("o", "time_zone"),
                ("o", "industry"),
                ("o", "city"),
                ("o", "tags"),
            ])
            .expr_as(
                Expr::col(("o", "archived_at")).cast_as("text"),
                "archived_at",
            )
            .expr_as(
                row_json
                    .clone()
                    .cast_json_field("contact_count")
                    .cast_as("bigint"),
                "contact_count",
            )
            .expr_as(
                row_json.clone().cast_json_field("primary_contact_email"),
                "primary_contact_email",
            )
            .expr_as(
                row_json.clone().cast_json_field("primary_contact_name"),
                "primary_contact_name",
            )
            .expr_as(
                row_json
                    .clone()
                    .cast_json_field("active_course_count")
                    .cast_as("bigint"),
                "active_course_count",
            )
            .expr_as(
                row_json
                    .clone()
                    .cast_json_field("active_order_count")
                    .cast_as("bigint"),
                "active_order_count",
            )
            .expr_as(
                row_json
                    .clone()
                    .cast_json_field("active_contract_count")
                    .cast_as("bigint"),
                "active_contract_count",
            )
            .expr_as(
                row_json
                    .clone()
                    .cast_json_field("member_count")
                    .cast_as("bigint"),
                "member_count",
            )
            .expr_as(
                row_json.cast_json_field("lms_enabled").cast_as("boolean"),
                "lms_enabled",
            );
    }
    query
        .from_as(("private", "company_directory"), "o")
        .order_by(("o", "id"), Order::Asc)
        .limit(250);
    if let Some(cursor) = after {
        query.and_where(Expr::col(("o", "id")).gt(uuid(cursor)));
    }
    if active {
        query.and_where(Expr::col(("o", "archived_at")).is_null());
    }
    all(db, &query).await
}

pub(super) async fn zone(db: &mut PgConnection, company: &str) -> Result<Option<PgRow>, Error> {
    let mut query = Query::select();
    query
        .column("time_zone")
        .from(("private", "company_directory"))
        .and_where(Expr::col("id").eq(uuid(company)))
        .and_where(Expr::col("archived_at").is_null());
    optional(db, &query).await
}

pub(super) async fn contacts(
    db: &mut PgConnection,
    company: &str,
    after: Option<&str>,
) -> Result<Vec<PgRow>, Error> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("c", "organisation_id")).cast_as("text"),
            "organisation_id",
        )
        .columns([
            ("c", "name"),
            ("c", "position"),
            ("c", "email"),
            ("c", "phone"),
            ("c", "notes"),
        ])
        .expr_as(
            Expr::col(("c", "archived_at")).cast_as("text"),
            "archived_at",
        )
        .from_as(("private", "company_directory_contacts"), "c")
        .and_where(Expr::col(("c", "organisation_id")).eq(uuid(company)))
        .order_by(("c", "id"), Order::Asc)
        .limit(250);
    if let Some(cursor) = after {
        query.and_where(Expr::col(("c", "id")).gt(uuid(cursor)));
    }
    all(db, &query).await
}

fn intake_query(user: &str) -> SelectStatement {
    let membership = Query::select()
        .column(("m", "organisation_id"))
        .from_as(("private", "company_directory_memberships"), "m")
        .and_where(Expr::col(("m", "organisation_id")).equals(("c", "id")))
        .and_where(Expr::col(("m", "user_id")).eq(auth_uid()))
        .take();
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
        .column(("c", "name"))
        .from_as(("private", "framework_companies"), "c")
        .and_where(Expr::col(("c", "listed")))
        .and_where(auth_uid().eq(uuid(user)))
        .and_where(Expr::exists(membership))
        .order_by(("c", "name"), Order::Asc)
        .order_by(("c", "id"), Order::Asc)
        .limit(10001);
    query
}

pub(super) async fn intake(db: &mut PgConnection, user: &str) -> Result<Vec<PgRow>, Error> {
    all(db, &intake_query(user)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_queries_preserve_order_and_membership_scope() {
        let user = "untrusted-user";
        let (sql, _) = statement(&intake_query(user));
        assert!(!sql.0.as_str().contains(user));
        assert!(sql.0.as_str().contains("$1"));
        assert!(sql.0.as_str().contains("EXISTS"));
        assert!(
            sql.0
                .as_str()
                .contains(r#""m"."organisation_id" = "c"."id""#)
        );
        assert!(
            sql.0
                .as_str()
                .contains(r#""m"."user_id" = (SELECT auth.uid())"#)
        );
    }
}
