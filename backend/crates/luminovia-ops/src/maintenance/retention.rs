//! Operator-owned delete ceilings used by the maintenance retention worker.
use super::scheduler::{self, Access};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use std::io::{self, Write};

fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.transaction_timestamp"))
}
fn cursor(job: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("maintenance", "cursor"))
            .and_where(Expr::col("job").eq(job))
            .take(),
    )
}
fn interval_hours(hours: Expr) -> Expr {
    Func::cust("pg_catalog.make_interval")
        .arg(0)
        .arg(0)
        .arg(0)
        .arg(0)
        .arg(hours)
        .into()
}
fn coalesce(left: Expr, right: Expr) -> Expr {
    Func::cust("COALESCE").arg(left).arg(right).into()
}
fn select_view(
    table: (&'static str, &'static str),
    fields: &[&'static str],
    job: &'static str,
    guard: Expr,
) -> SelectStatement {
    let mut query = Query::select();
    query.from_as(table, "x");
    for &field in fields {
        query.column(("x", field));
    }
    query.expr_as(true, "lock_only");
    query.and_where(cursor(job)).and_where(guard).take()
}
fn render(
    w: &mut impl Write,
    name: &'static str,
    query: SelectStatement,
    access: Access,
) -> io::Result<()> {
    scheduler::view(w, "maintenance", super::LOGIN, name, query, access)
}

pub(super) fn install(w: &mut impl Write) -> io::Result<()> {
    let activity = select_view(
        ("private", "administration_activity"),
        &["id", "created_at"],
        "administration-activity",
        Expr::col(("x", "created_at")).lte(now().sub(Expr::val("720 hours").cast_as("interval"))),
    );
    render(w, "activity", activity, Access::DeleteLocked)?;

    for (name, table) in [("plans", "deletion_plans"), ("permits", "deletion_permits")] {
        let expired = select_view(
            ("private", table),
            &["id", "expires_at"],
            "administration-activity",
            Expr::col(("x", "expires_at")).lte(now()),
        );
        render(w, name, expired, Access::DeleteLocked)?;
    }
    let login_attempt = select_view(
        ("private", "login_attempt_budget"),
        &["identifier_hash", "window_start"],
        "login-attempt",
        Expr::col(("x", "window_start")).lt(now().sub(Expr::val("1 hour").cast_as("interval"))),
    );
    render(w, "login_attempt", login_attempt, Access::DeleteLocked)?;

    let webhook = select_view(
        ("private", "company_course_webhook_deliveries"),
        &["id", "occurred_at"],
        "company-course-webhook",
        Expr::col(("x", "occurred_at")).lt(now().sub(Expr::val("720 hours").cast_as("interval"))),
    );
    render(w, "webhook", webhook, Access::DeleteLocked)?;

    let retention = coalesce(
        Expr::col(("r", "retention_hours")),
        Expr::col(("d", "hours")),
    );
    let room_retention = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "chat_rooms"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "chat_retention_default"),
                "d",
                Expr::val(true),
            )
            .and_where(Expr::col(("r", "id")).equals(("x", "room_id")))
            .and_where(retention.clone().gt(0))
            .and_where(Expr::col(("x", "created_at")).lte(now().sub(interval_hours(retention))))
            .take(),
    );
    let completed = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "status")).eq("completed"))
            .and_where(Expr::col(("op", "kind")).eq("message"))
            .and_where(Expr::col(("op", "target_id")).equals(("x", "id")))
            .take(),
    );
    let fence = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("pg_catalog", "pg_trigger"))
            .and_where(Expr::col("tgrelid").eq(Expr::val("public.messages").cast_as("regclass")))
            .and_where(Expr::col("tgname").eq("permanent_deletion_fence"))
            .and_where(Expr::col("tgenabled").is_in(["O", "A"]))
            .and_where(
                Expr::col("tgfoid")
                    .eq(Expr::val("private.guard_permanent_deletion()").cast_as("regprocedure")),
            )
            .take(),
    );
    let messages = select_view(
        ("public", "messages"),
        &["id", "created_at", "room_id"],
        "chat",
        Expr::col(("x", "created_at"))
            .lte(now().sub(Expr::val("8 hours").cast_as("interval")))
            .and(room_retention)
            .and(completed.not())
            .and(fence),
    );
    render(w, "messages", messages, Access::DeleteLocked)?;

    let notifications = select_view(
        ("public", "notifications"),
        &["resource_id"],
        "chat",
        Expr::col(("x", "kind")).eq("chat_message").and(
            Expr::col(("x", "resource_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("maintenance", "messages"))
                    .take(),
            ),
        ),
    );
    render(w, "notifications", notifications, Access::Delete)?;
    for (name, table) in [
        ("reactions", "message_reactions"),
        ("revisions", "chat_message_revisions"),
    ] {
        let dependants = select_view(
            ("public", table),
            &["message_id"],
            "chat",
            Expr::col(("x", "message_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("maintenance", "messages"))
                    .take(),
            ),
        );
        render(w, name, dependants, Access::Delete)?;
    }
    let mentions = Query::select()
        .column(("x", "created_at"))
        .expr_as(
            Expr::col(("x", "result")).binary(
                sea_query::extension::postgres::PgBinOper::CastJsonField,
                "id",
            ),
            "message",
        )
        .expr_as(true, "lock_only")
        .from_as(("private", "chat_mention_requests"), "x")
        .and_where(cursor("chat"))
        .and_where(
            Expr::col(("x", "result"))
                .binary(
                    sea_query::extension::postgres::PgBinOper::CastJsonField,
                    "id",
                )
                .in_subquery(
                    Query::select()
                        .expr(Expr::col("id").cast_as("text"))
                        .from(("maintenance", "messages"))
                        .take(),
                ),
        )
        .take();
    render(w, "mentions", mentions, Access::Delete)?;
    let tasks = select_view(
        ("private", "work_tasks"),
        &[
            "id",
            "source_message_id",
            "version",
            "updated_at",
            "request_payload",
        ],
        "chat",
        Expr::col(("x", "source_message_id")).in_subquery(
            Query::select()
                .column("id")
                .from(("maintenance", "messages"))
                .take(),
        ),
    );
    render(w, "tasks", tasks, Access::DetachTask)?;
    let defaults = select_view(
        ("private", "chat_retention_default"),
        &["hours"],
        "chat",
        Expr::val(true),
    );
    render(w, "defaults", defaults, Access::Read)?;
    let rooms = select_view(
        ("public", "chat_rooms"),
        &["id", "retention_hours"],
        "chat",
        Expr::val(true),
    );
    render(w, "rooms", rooms, Access::Read)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retention_views_keep_hard_cutoffs_and_narrow_rights() {
        let mut output = Vec::new();
        install(&mut output).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert_eq!(sql.matches(r#"AS "lock_only""#).count(), 13);
        assert!(sql.contains("720 hours"));
        assert!(sql.contains("permanent_deletion_fence"));
        assert!(sql.contains("maintenance.messages"));
        assert!(sql.contains("grant select,delete on maintenance.notifications"));
        assert!(sql.contains("grant select,update(source_message_id,version,updated_at,request_payload) on maintenance.tasks"));
    }
}
