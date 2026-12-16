//! Task and draft visibility is determined by the session-scoped views.
//! Never project an editable payload for a list or a completed offer.
use super::{Actor, Drafts, MAX_PAYMENTS, Page, PgConnection, PgRow, ReadError};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, JoinType, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
type Result<T> = std::result::Result<T, ReadError>;
const LIMIT: u64 = MAX_PAYMENTS as u64 + 1;

pub(super) async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["internal", "courses", "jobs"])
            .from(("private", "work_actor")),
    );
    let (id, internal, courses, jobs) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(Actor {
        id,
        internal,
        courses,
        jobs,
    })
}
pub(super) async fn assignees(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("display_name")
            .from(("private", "work_assignees"))
            .order_by("display_name", Order::Asc)
            .order_by(("work_assignees", "id"), Order::Asc)
            .limit(LIMIT),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn visible() -> SelectStatement {
    let mut q = Query::select();
    for field in [
        "id",
        "due_at",
        "creator_id",
        "assignee_id",
        "source_message_id",
        "room_id",
        "created_at",
        "updated_at",
    ] {
        q.expr_as(text(field), field);
    }
    q.columns([
        "title",
        "description",
        "scope",
        "state",
        "time_zone",
        "version",
        "display_name",
    ])
    .from(("private", "work_visible"))
    .take()
}
pub(in crate::invoice_repository) async fn task(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(visible().and_where(Expr::col("id").eq(uuid(key))));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
fn task_page(page: Page) -> SelectStatement {
    let mut q = visible();
    if !page.p_state.is_empty() {
        q.and_where(Expr::col("state").eq(page.p_state));
    }
    let column = |name: &'static str| Expr::col(("work_visible", name));
    if let (Some(at), Some(key)) = (page.p_before_at, page.p_before_id) {
        let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
        q.and_where(
            Expr::tuple([column("created_at"), column("id")]).lt(Expr::tuple([time, uuid(&key)])),
        );
    }
    q.order_by(("work_visible", "created_at"), Order::Desc)
        .order_by(("work_visible", "id"), Order::Desc)
        .limit(page.p_limit as u64)
        .take()
}
pub(super) async fn tasks(db: &mut PgConnection, page: Page) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&task_page(page));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn templates(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["title", "shared", "version", "archived"])
            .expr_as(text("items"), "items")
            .expr_as(text("creator_id"), "creator_id")
            .from(("private", "work_templates"))
            .order_by("created_at", Order::Desc)
            .order_by(("work_templates", "id"), Order::Asc)
            .limit(LIMIT),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
fn related(key: &str, closeout: bool) -> SelectStatement {
    let mut q = Query::select();
    let relation = if closeout {
        "work_closeout"
    } else {
        q.column(("t", "description"));
        "work_escalations"
    };
    for col in ["title", "time_zone", "state", "version"] {
        q.column(("t", col));
    }
    for col in ["due_at", "creator_id", "assignee_id"] {
        q.expr_as(Expr::col(("t", col)).cast_as("text"), col);
    }
    q.expr_as(Expr::col(("v", "run_id")).cast_as("text"), "run_id")
        .from_as(("private", "work_visible"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", relation),
            "v",
            Expr::col(("t", "id")).equals(("v", "id")),
        )
        .and_where(Expr::col(("t", "id")).eq(uuid(key)))
        .take()
}
pub(super) async fn detail(db: &mut PgConnection, id: &str, closeout: bool) -> Result<PgRow> {
    let (sql, args) = statement(&related(id, closeout));
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)
}
pub(super) async fn presets(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<(String, i32, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["revision", "name"])
            .expr(text("config"))
            .from(("private", "work_presets"))
            .and_where(Expr::col("organisation_id").eq(uuid(id)))
            .limit(LIMIT),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn draft_page(args: Drafts) -> SelectStatement {
    let mut q = Query::select();
    let editing = Expr::col("state").eq(Expr::Constant("editing".into()));
    q.expr_as(text("id"), "id")
        .columns(["revision", "state"])
        .expr_as(text("updated_at"), "updated_at")
        .expr_as(text("job_id"), "job_id")
        .expr_as(
            Expr::col("payload")
                .get_json_field("values")
                .cast_json_field("title"),
            "title",
        )
        .from(("private", "work_drafts"));
    q.and_where(match args.p_course_run_id {
        Some(run) => Expr::col("course_run_id").eq(uuid(&run)),
        None => Expr::col("course_run_id").is_null(),
    });
    let empty = Expr::val(None::<String>).cast_as("text");
    if let Some(key) = args.p_draft_id {
        q.and_where(Expr::col("id").eq(uuid(&key)))
            .expr_as(
                Expr::case(editing, text("payload")).finally(empty),
                "payload",
            )
            .limit(1);
    } else {
        // Reserve capacity for editable drafts before ordering the selected page in Rust.
        q.expr_as(empty, "payload")
            .order_by_expr(editing, Order::Desc)
            .order_by(("work_drafts", "updated_at"), Order::Desc)
            .order_by(("work_drafts", "id"), Order::Asc)
            .limit(100);
    }
    q.and_where(Expr::col("state").is_not_null()).take()
}
pub(super) async fn drafts(db: &mut PgConnection, args: Drafts) -> Result<Vec<PgRow>> {
    let (sql, values) = statement(&draft_page(args));
    Ok(sqlx::query_with(sql, values).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::{Drafts, draft_page, related, statement};
    #[test]
    fn visibility_projections_are_specific_to_the_requested_operation() {
        let key = "private-key";
        assert!(!statement(&related(key, true)).0.0.contains("description"));
        assert!(statement(&related(key, false)).0.0.contains("description"));
        let query = |draft| {
            statement(&draft_page(Drafts {
                p_course_run_id: None,
                p_draft_id: draft,
            }))
            .0
            .0
        };
        let list = query(None);
        assert!(!list.contains(r#"CAST("payload" AS text)"#));
        assert!(list.contains(r#""course_run_id" IS NULL"#));
        let detail = query(Some(key.into()));
        assert!(!detail.contains(key));
        assert!(detail.contains("CASE") && detail.contains("editing"));
    }
}
