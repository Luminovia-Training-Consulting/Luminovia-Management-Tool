//! Bounded reads for command rate and capacity checks. Each variant keeps its
//! original scoped view, ordering and eligibility predicate.
use super::{Capacity, Rate, period};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

/// Read the timestamp at the rate boundary in descending order.
pub(super) async fn boundary(
    db: &mut PgConnection,
    rate: Rate,
) -> Result<Option<String>, sqlx::Error> {
    let (view, maximum, dated) = match rate {
        Rate::ForumPost => ("forum_own_posts", 20, false),
        Rate::ForumRevision => ("forum_own_revisions", 20, false),
        Rate::ForumReport => ("forum_own_cases", 5, false),
        Rate::WikiRevision => ("wiki_author_revisions", 20, true),
        Rate::Reservation => ("reservation_recent", 10, false),
    };
    let mut query = Query::select();
    query
        .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
        .from(("private", view))
        .order_by((view, "created_at"), Order::Desc)
        .offset(maximum - 1)
        .limit(1);
    // Only the wiki query excludes undated records.
    if dated {
        query.and_where(Expr::col("created_at").is_not_null());
    }
    let (sql, args) = statement(&query);
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

/// Probe the last occupied slot. Deleted thread entries remain in the view.
pub(super) async fn full(
    db: &mut PgConnection,
    capacity: Capacity<'_>,
) -> Result<bool, sqlx::Error> {
    let mut query = Query::select();
    let maximum = match capacity {
        Capacity::WorkflowTemplates => {
            query
                .column("owned")
                .from(("private", "workflow_owned_templates"));
            100
        }
        Capacity::PlanTemplates => {
            query
                .column("owned")
                .from(("private", "plan_ops_owned_templates"));
            100
        }
        Capacity::CreatorDrafts => {
            query
                .column("id")
                .from(("private", "creator_edit_drafts"))
                .and_where(Expr::col("state").eq(Expr::Constant("editing".into())));
            100
        }
        Capacity::Tasks => {
            query
                .column("id")
                .from(("private", "work_edit_tasks"))
                .and_where(
                    Expr::col("creator_id").eq(crate::invoice_repository::builder::auth_uid()),
                );
            5000
        }
        Capacity::Thread(id) => {
            query
                .expr(Expr::Constant(1.into()))
                .from(("private", "forum_entries"))
                .and_where(
                    Expr::col("thread_id")
                        .eq(Expr::val(id.to_owned()).cast_as("text").cast_as("uuid")),
                );
            500
        }
        Capacity::ActiveTokens(now) => {
            query
                .column("id")
                .from(("private", "api_token_metadata"))
                .and_where(Expr::col("revoked_at").is_null())
                .and_where(
                    Expr::col("expires_at").gt(Expr::val(period::utc(now))
                        .cast_as("text")
                        .cast_as("timestamptz")),
                );
            10
        }
    };
    query.offset(maximum - 1).limit(1);
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
