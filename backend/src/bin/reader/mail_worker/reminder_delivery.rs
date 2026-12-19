//! Newly inserted reminders stay visible to their creating transaction only.
use super::{install, reminders::refresh};
use sea_query::{Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

pub(super) fn views(out: &mut impl Write, login: &str) -> io::Result<()> {
    let kinds = Expr::col("kind").is_in([
        "task_due",
        "session_reminder",
        "qualification_expiring",
        "contract_expiring",
        "course_start_lecturer_reminder",
        "course_start_company_reminder",
    ]);
    let operation = refresh(&["refresh_email", "refresh_push"]);
    let recipients = |table: &'static str| {
        Expr::col("user_id").in_subquery(
            Query::select()
                .column("user_id")
                .from(("private", table))
                .take(),
        )
    };
    let insert = Query::select()
        .columns(["user_id", "kind", "resource_id", "id", "created_at"])
        .from(("public", "notifications"))
        .and_where(kinds.clone())
        .and_where(recipients("relay_reminder_email").or(recipients("relay_reminder_push")))
        .and_where(operation.clone())
        .take();
    install(
        out,
        "reminder_insert",
        insert,
        "insert(user_id,kind,resource_id),select(id)",
    )?;
    writeln!(
        out,
        "comment on view private.relay_reminder_insert is 'Luminovia Rust reminders v1 {login}';"
    )?;
    let xid = Expr::from(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")).cast_as("xid");
    let due = Query::select()
        .columns(["id", "user_id", "created_at"])
        .from(("public", "notifications"))
        .and_where(Expr::col("xmin").eq(xid))
        .and_where(Expr::col("created_at").eq(Func::cust("pg_catalog.transaction_timestamp")))
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(
            Expr::custom_keyword("CURRENT_USER").eq(Expr::val("service_role").cast_as("name")),
        )
        .and_where(operation)
        .and_where(kinds)
        .take();
    install(out, "due_rows", due, "select")
}

#[test]
fn reminder_deliveries_are_scoped_to_the_current_transaction_and_device() {
    let mut buffer = Vec::new();
    views(&mut buffer, "fixture_worker").unwrap();
    super::reminder_outbox::views(&mut buffer).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    for guard in [
        "pg_current_xact_id_if_assigned",
        "transaction_timestamp",
        "SESSION_USER",
        "fixture_worker",
        "refresh_email",
        "refresh_push",
        r#""n"."created_at" = "o"."occurrence_at""#,
        r#""d"."consent_generation" = "o"."subscription_generation""#,
    ] {
        assert!(sql.contains(guard), "missing reminder guard {guard}");
    }
    assert_eq!(sql.matches("with local check option").count(), 3);
}
