//! SeaQuery persistence for support request idempotency.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{CommonTableExpression, DeleteStatement, Expr, ExprTrait, Query, WithQuery};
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
                crate::invoice_repository::builder::auth_uid(),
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
                crate::invoice_repository::builder::auth_uid(),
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
                crate::invoice_repository::builder::auth_uid(),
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
                    .and_where(Expr::col("id").ne(crate::invoice_repository::builder::auth_uid()))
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

fn visible_links_query(keys: [&[String]; 3]) -> Option<sea_query::SelectStatement> {
    use sea_query::UnionType;
    const TABLES: [&str; 3] = ["assist_courses", "assist_claims", "assist_organisations"];
    let mut query: Option<sea_query::SelectStatement> = None;
    for (kind, (table, ids)) in TABLES.iter().zip(keys).enumerate() {
        if ids.is_empty() {
            continue;
        }
        let branch = Query::select()
            .expr_as(Expr::Constant((kind as i32).into()), "kind")
            .expr_as(text("id"), "id")
            .from(("private", *table))
            .and_where(uuid_set("id", ids))
            .take();
        if let Some(combined) = query.as_mut() {
            combined.union(UnionType::All, branch);
        } else {
            query = Some(branch);
        }
    }
    query
}

pub(super) async fn visible_links(
    db: &mut PgConnection,
    keys: [&[String]; 3],
) -> Result<Vec<(i32, String)>, sqlx::Error> {
    let Some(query) = visible_links_query(keys) else {
        return Ok(Vec::new());
    };
    let (sql, args) = statement(&query);
    sqlx::query_as_with(sql, args).fetch_all(db).await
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
        .and_where(Expr::col("recipient").ne(crate::invoice_repository::builder::auth_uid()))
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
                crate::invoice_repository::builder::auth_uid(),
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

fn delete_ticket_query(key: &str, version: i32) -> WithQuery {
    let mut query = WithQuery::new();
    let mut ticket = delete_query("assist_delete_ticket", "id", key, Some(version));
    ticket.returning_col("id");
    let mut deleted_ticket = CommonTableExpression::new();
    deleted_ticket.table_name("deleted_ticket").query(ticket);
    query.cte(deleted_ticket);
    let ticket_deleted = Expr::exists(
        Query::select()
            .expr(Expr::Constant(1_i32.into()))
            .from("deleted_ticket")
            .take(),
    );
    for (name, view, column) in [
        (
            "deleted_notifications",
            "assist_delete_notifications",
            "resource_id",
        ),
        (
            "deleted_attachments",
            "assist_delete_attachments",
            "ticket_id",
        ),
        ("deleted_events", "assist_delete_events", "ticket_id"),
        ("deleted_messages", "assist_delete_messages", "ticket_id"),
        ("deleted_requests", "assist_delete_requests", "ticket_id"),
    ] {
        let mut child_delete = delete_query(view, column, key, None);
        child_delete.and_where(ticket_deleted.clone());
        let mut cte = CommonTableExpression::new();
        cte.table_name(name).query(child_delete);
        query.cte(cte);
    }
    query.query(
        Query::select()
            .expr(Expr::Constant(1_i32.into()))
            .from("deleted_ticket")
            .take(),
    );
    query
}

pub(super) async fn delete_ticket(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&delete_ticket_query(key, version));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_ticket_query_guards_child_deletes_on_matching_ticket_cte() {
        let (sql, _) = statement(&delete_ticket_query(
            "22222222-2222-4222-8222-222222222222",
            4,
        ));
        let text = sql.0;
        let ticket_pos = text.find(r#"WITH "deleted_ticket" AS"#);
        assert!(
            ticket_pos.is_some(),
            "deleted_ticket CTE must run first: {text}"
        );
        assert!(text.contains(r#""version" = $2"#));
        assert_eq!(
            text.matches("EXISTS(").count(),
            5,
            "every child DELETE CTE must check EXISTS: {text}"
        );
        assert_eq!(
            text.matches(r#"FROM "deleted_ticket""#).count(),
            6,
            "every child DELETE CTE and final SELECT must reference deleted_ticket: {text}"
        );
        for view in [
            "assist_delete_notifications",
            "assist_delete_attachments",
            "assist_delete_events",
            "assist_delete_messages",
            "assist_delete_requests",
        ] {
            let view_pos = text.find(view).unwrap_or(0);
            assert!(
                view_pos > ticket_pos.unwrap_or(usize::MAX),
                "{view} must appear after deleted_ticket"
            );
        }
    }
}
