//! SeaQuery persistence for support request idempotency.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{DeleteStatement, Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;
pub(super) async fn prior(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
) -> Result<Option<(bool, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(
                Expr::col("signature").eq(Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")),
            )
            .expr_as(text("ticket_id"), "ticket_id")
            .from(("private", "assist_write_requests"))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn receipt(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
    key: &str,
    at: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_write_requests"))
            .columns([
                "actor_id",
                "request_id",
                "signature",
                "ticket_id",
                "created_at",
            ])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(token),
                Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
                uuid(key),
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn ticket(
    db: &mut PgConnection,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("requester_id"), "requester_id")
            .expr_as(text("status"), "status")
            .expr_as(text("assigned_to"), "assigned_to")
            .column("version")
            .expr_as(text("closed_at"), "closed_at")
            .expr_as(text("course_run_id"), "course_run_id")
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("organisation_id"), "organisation_id")
            .from(("private", "assist_update_ticket"))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn attachment_current(
    db: &mut PgConnection,
    document: &str,
) -> Result<Option<Option<String>>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("current_version_id"), "current_version_id")
            .from(("private", "assist_update_documents"))
            .and_where(Expr::col("id").eq(uuid(document)))
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn attachment_versions(
    db: &mut PgConnection,
    document: &str,
) -> Result<Vec<(String, String, bool, i32)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("status"), "status")
            .expr(Expr::col("sha256").is_not_null())
            .column("version")
            .from(("private", "assist_update_versions"))
            .and_where(Expr::col("document_id").eq(uuid(document)))
            .limit(2),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn attach_file(
    db: &mut PgConnection,
    key: &str,
    document: &str,
    version: &str,
    internal: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_update_files"))
            .columns([
                "ticket_id",
                "document_id",
                "version_id",
                "attached_by",
                "internal",
            ])
            .values_panic([
                uuid(key),
                uuid(document),
                uuid(version),
                Func::cust("auth.uid").into(),
                Expr::val(internal),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn staff_target(
    db: &mut PgConnection,
    assignee: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "assist_write_staff"))
            .and_where(
                Expr::col("id").eq(Expr::val(assignee.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid")),
            ),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn event_created(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_write_events"))
            .columns(["ticket_id", "actor_id", "action"])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::val("created"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn created_alerts(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_write_alerts"))
            .columns(["user_id", "kind", "resource_id"])
            .select_from_checked(
                Query::select()
                    .column("id")
                    .expr(Expr::val("support_update"))
                    .expr(uuid(key))
                    .from(("private", "assist_write_staff"))
                    .and_where(Expr::col("id").ne(Func::cust("auth.uid")))
                    .take(),
            )
            .on_conflict(sea_query::OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) enum Rate {
    Tickets,
    Requests,
}

pub(super) async fn rate_cutoff(
    db: &mut PgConnection,
    rate: Rate,
) -> Result<Option<String>, sqlx::Error> {
    use sea_query::Order;
    let (table, offset) = match rate {
        Rate::Tickets => ("assist_write_tickets", 9),
        Rate::Requests => ("assist_write_requests", 29),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("created_at"))
            .from_as(("private", table), "t")
            .and_where(Expr::col("created_at").is_not_null())
            .order_by(("t", "created_at"), Order::Desc)
            .limit(1)
            .offset(offset),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn visible_link(
    db: &mut PgConnection,
    kind: usize,
    key: &str,
) -> Result<bool, sqlx::Error> {
    let table = ["assist_courses", "assist_claims", "assist_organisations"][kind];
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", table))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn notify(
    db: &mut PgConnection,
    key: &str,
    requester: &str,
    target: Option<String>,
    at: &str,
) -> Result<(), sqlx::Error> {
    use sea_query::{OnConflict, UnionType};
    let staff = Query::select()
        .column("id")
        .from(("private", "assist_write_staff"))
        .and_where(
            Expr::val(target.is_none())
                .or(Expr::col("id").eq(Expr::val(target).cast_as("text").cast_as("uuid"))),
        )
        .take();
    let recipients = Query::select()
        .expr_as(uuid(requester), "recipient")
        .union(UnionType::Distinct, staff)
        .take();
    let alerts = Query::select()
        .column("recipient")
        .expr(Expr::Constant("support_update".into()))
        .expr(uuid(key))
        .from_subquery(recipients, "recipients")
        .and_where(Expr::col("recipient").ne(Func::cust("auth.uid")))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_write_alerts"))
            .columns(["user_id", "kind", "resource_id"])
            .select_from_checked(alerts)
            .on_conflict(
                OnConflict::columns(["user_id", "kind", "resource_id"])
                    .value("read_at", Expr::Constant(Option::<String>::None.into()))
                    .value(
                        "created_at",
                        Expr::val(at.to_owned())
                            .cast_as("text")
                            .cast_as("timestamptz"),
                    )
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn event(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    reason: &str,
    previous: Option<&str>,
    target: Option<&str>,
    internal: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_write_events"))
            .columns([
                "ticket_id",
                "actor_id",
                "action",
                "reason",
                "previous_status",
                "new_status",
                "internal",
            ])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::val(action.to_owned()),
                Expr::val(reason.to_owned()),
                Expr::val(previous.map(str::to_owned)),
                Expr::val(target.map(str::to_owned)),
                Expr::val(internal),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) fn delete_query(
    view: &'static str,
    column: &'static str,
    key: &str,
    version: Option<i32>,
) -> DeleteStatement {
    let mut query = Query::delete();
    query
        .from_table(("private", view))
        .and_where(Expr::col(column).eq(uuid(key)));
    if let Some(expected) = version {
        query.and_where(Expr::col("version").eq(expected));
    }
    query
}

pub(super) async fn delete_ticket(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<bool, sqlx::Error> {
    for (view, column) in [
        ("assist_delete_notifications", "resource_id"),
        ("assist_delete_attachments", "ticket_id"),
        ("assist_delete_events", "ticket_id"),
        ("assist_delete_messages", "ticket_id"),
        ("assist_delete_requests", "ticket_id"),
    ] {
        let (sql, args) = statement(&delete_query(view, column, key, None));
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    let (sql, args) = statement(&delete_query(
        "assist_delete_ticket",
        "id",
        key,
        Some(version),
    ));
    let deleted = sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected();
    Ok(deleted == 1)
}
