//! Enquiry projections, locked commands and their installer signatures.
use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement, extension::postgres::PgExpr};

use crate::invoice_repository::{
    MAX_PAYMENTS,
    activity_dao::{business, business_write, wire},
};
use std::sync::LazyLock;
pub(super) enum Choice {
    Company,
    Template,
    Staff,
}

pub(super) async fn choices(db: &mut PgConnection, kind: Choice) -> Result<Vec<(String, String)>> {
    let table = match kind {
        Choice::Company => "intake_clients",
        Choice::Template => "intake_templates",
        Choice::Staff => "intake_staff",
    };
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("label")
            .from(("private", table))
            .order_by("label", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn inbox_query(status: &str, at: Option<&str>, key: Option<&str>, limit: i64) -> SelectStatement {
    let mut q = Query::select();
    q.expr_as(Expr::col(("e", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("company_name"),
            "company_name",
        )
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("topic"),
            "topic",
        )
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("email"),
            "email",
        )
        .columns(["status", "version"])
        .expr_as(
            Expr::col(("e", "received_at")).cast_as("text"),
            "received_at",
        )
        .expr_as(Expr::col(("e", "updated_at")).cast_as("text"), "updated_at")
        .column("responsible_name")
        .from_as(("private", "intake_records"), "e");
    if !status.is_empty() {
        q.and_where(Expr::col(("e", "status")).eq(status.to_owned()));
    }
    if let Some((cursor_at, cursor_key)) = at.zip(key) {
        q.and_where(
            Expr::tuple([Expr::col(("e", "updated_at")), Expr::col(("e", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(cursor_at.to_owned())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                    uuid(cursor_key),
                ],
            )),
        );
    }
    q.order_by(("e", "updated_at"), Order::Desc)
        .order_by(("e", "id"), Order::Desc)
        .limit(limit as u64)
        .to_owned()
}

pub(super) async fn inbox(
    db: &mut PgConnection,
    status: &str,
    at: Option<&str>,
    key: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&inbox_query(status, at, key, limit));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn history(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("h", "id")).cast_as("text"), "id")
            .columns(["action", "reason", "actor_name"])
            .expr_as(Expr::col(("h", "created_at")).cast_as("text"), "created_at")
            .from_as(("private", "intake_history"), "h")
            .and_where(Expr::col(("h", "enquiry_id")).eq(uuid(key)))
            .order_by(("h", "created_at"), Order::Asc)
            .order_by(("h", "id"), Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn detachment_query(run: &str, org: &str) -> SelectStatement {
    Query::select()
        .columns(["published", "kind"])
        .expr_as(text("starts_at"), "starts_at")
        .column("status")
        .from(("private", "intake_detachment"))
        .and_where(Expr::col("id").eq(uuid(run)))
        .and_where(Expr::col("organisation_id").eq(uuid(org)))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) async fn visit(
    db: &mut PgConnection,
    run: &str,
    org: &str,
    visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&detachment_query(run, org));
    crate::invoice_repository::period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}
pub(in crate::invoice_repository) fn intake_signatures() -> &'static [&'static str] {
    static WIRE: LazyLock<String> = LazyLock::new(|| statement(&detachment_query("", "")).0.0);
    static BOTH: LazyLock<[&str; 2]> = LazyLock::new(|| {
        [
            crate::invoice_repository::amendments::INTAKE_DETACHMENT,
            &WIRE,
        ]
    });
    &*BOTH
}
pub(super) async fn lock(db: &mut PgConnection, exclusive: bool) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("payload"), "payload")
            .columns(["status", "version"])
            .expr_as(text("responsible_id"), "responsible_id")
            .expr_as(text("organisation_id"), "organisation_id")
            .expr_as(text("course_run_id"), "course_run_id")
            .from(("private", "intake_write_rows"))
            .lock(if exclusive {
                sea_query::LockType::Update
            } else {
                sea_query::LockType::Share
            }),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
#[derive(Default)]
pub(super) struct Change<'a> {
    pub status: &'a str,
    pub assignee: Option<String>,
    pub org: Option<String>,
    pub run: Option<String>,
    pub next: i32,
    pub at: String,
    pub version: i32,
}
impl Change<'_> {
    fn query(self) -> sea_query::WithQuery {
        let optional = |v: Option<String>| Expr::val(v).cast_as("text").cast_as("uuid");
        let write = Query::update()
            .table(("private", "intake_write_rows"))
            .value("status", self.status.to_owned())
            .value("responsible_id", optional(self.assignee))
            .value("organisation_id", optional(self.org))
            .value("course_run_id", optional(self.run))
            .value("version", self.next)
            .value(
                "updated_at",
                Expr::val(self.at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("version").eq(self.version))
            .returning_col("id")
            .take();
        business_write(
            write,
            business(
                "website_enquiries",
                "updated",
                Expr::col(("c", "id")).cast_as("uuid"),
            ),
            Some(Query::select().column("id").take()),
        )
    }
    pub(super) async fn apply(self, db: &mut PgConnection) -> Result<Option<PgRow>> {
        let (sql, args) = statement(&self.query());
        Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
    }
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn enquiry_hooks() -> &'static [Hook] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(Change::default().query()));
    static TEXT: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("private.website_enquiries", "id", "all", &*TEXT)]);
    &*HOOKS
}
#[test]
fn command_fingerprints_are_independent_of_assignment_and_scope() {
    assert_eq!(
        intake_signatures()[1],
        statement(&detachment_query("run", "company")).0.0
    );
    let write = Change {
        assignee: Some("person".into()),
        version: 9,
        next: 10,
        ..Default::default()
    };
    assert_eq!(enquiry_hooks()[0].3[0], wire(write.query()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_binds_cursor_and_orders_by_source_columns() {
        let (sql, _) = statement(&inbox_query(
            "reviewing",
            Some("2026-01-01T00:00:00Z"),
            Some("00000000-0000-0000-0000-000000000001"),
            41,
        ));
        assert!(!sql.0.as_str().contains("reviewing"));
        assert!(!sql.0.as_str().contains("2026-01-01"));
        assert!(
            sql.0
                .as_str()
                .contains(r#"ORDER BY "e"."updated_at" DESC, "e"."id" DESC"#)
        );
        assert!(sql.0.as_str().contains("timestamptz"));
        assert!(sql.0.as_str().contains("uuid"));
    }
}
