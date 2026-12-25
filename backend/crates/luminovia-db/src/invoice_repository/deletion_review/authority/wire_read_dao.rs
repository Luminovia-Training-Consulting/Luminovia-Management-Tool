//! Fixed permission-scoped reads for deletion review.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};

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
            .and_where(
                Expr::col(("m", "user_id")).eq(crate::invoice_repository::builder::auth_uid()),
            )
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
            .and_where(Expr::col(("a", "id")).eq(crate::invoice_repository::builder::auth_uid()))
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
            .and_where(Expr::col("user_id").eq(crate::invoice_repository::builder::auth_uid())),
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

// Every entry fences the whole run, even a blank readiness record.
const REFERENCES: &[(&str, &str, &str)] = &[
    ("public", "jobs", "course_run_id"),
    ("private", "course_readiness_settings", "course_run_id"),
    ("private", "course_readiness_tasks", "course_run_id"),
    ("private", "course_preparation_items", "run_id"),
    ("private", "course_workspace_settings", "run_id"),
    ("public", "course_enrolments", "course_run_id"),
    ("public", "course_reviews", "course_run_id"),
    ("private", "course_class_assignments", "course_id"),
    ("private", "course_completion_records", "run_id"),
    ("private", "course_evaluations", "run_id"),
    ("private", "course_feedback", "run_id"),
    ("private", "course_submissions", "run_id"),
    ("private", "course_resources", "run_id"),
    ("private", "course_exam_documents", "run_id"),
    ("private", "course_timed_exams", "run_id"),
    ("private", "course_text_exam_versions", "run_id"),
    ("private", "course_assignments", "run_id"),
    ("private", "course_quizzes", "run_id"),
    ("private", "course_h5p_packages", "run_id"),
    ("private", "course_scorm_packages", "run_id"),
    ("private", "lti_course_registrations", "run_id"),
    ("private", "course_content_drafts", "course_run_id"),
    ("private", "course_content_revisions", "course_run_id"),
    ("private", "course_welcome_revisions", "course_run_id"),
    ("private", "training_course_delivery", "course_run_id"),
];
fn missing(table: (&'static str, &'static str), condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(table)
            .and_where(condition)
            .take(),
    )
    .not()
}
fn draft_query(id: &str, at: String) -> sea_query::SelectStatement {
    let linked = |key: &'static str| Expr::col(key).equals(("r", "id"));
    let mut q = Query::select();
    q.column(("r", "id"))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("r", "id")).eq(uuid(id)))
        .and_where(
            Expr::col(("r", "creation_origin"))
                .cast_as("text")
                .eq("company"),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("r", "published")).not())
        .and_where(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")))
        .and_where(Expr::col(("t", "building_block_id")).is_null())
        .and_where(Expr::col(("t", "building_block_source_id")).is_null())
        .and_where(Expr::exists(
            Query::select()
                .column("edition")
                .from(("private", "installation_identity"))
                .and_where(Expr::col("edition").cast_as("text").eq("internal"))
                .take(),
        ));
    for &(schema, table, key) in REFERENCES {
        q.and_where(missing((schema, table), linked(key)));
    }
    q.and_where(missing(
        ("public", "chat_rooms"),
        linked("course_run_id").and(Expr::col("kind").cast_as("text").eq("participant_course")),
    ))
    .and_where(missing(
        ("private", "learning_program_courses"),
        linked("course_id").or(linked("curriculum_course_id")),
    ))
    .and_where(missing(
        ("private", "course_meeting_links"),
        linked("course_run_id").and(Expr::col("url").ne("").or(Expr::col("company_platform"))),
    ))
    .and_where(missing(
        ("public", "course_sessions"),
        linked("course_run_id")
            .and(Expr::col("starts_at").lte(Expr::val(at).cast_as("text").cast_as("timestamptz"))),
    ))
    .and_where(
        Expr::exists(
            Query::select()
                .column(("s", "id"))
                .from_as(("public", "course_sessions"), "s")
                .inner_join(
                    ("private", "course_attendance"),
                    Expr::col("session_id").equals(("s", "id")),
                )
                .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
                .take(),
        )
        .not(),
    );
    q
}

pub(super) async fn unused_draft(db: &mut PgConnection, id: &str, at: String) -> Result<bool> {
    let (sql, args) = statement(&draft_query(id, at));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn job_organisations(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    let org = |alias: &'static str| Expr::col((alias, "organisation_id")).cast_as("text");
    let (sql, args) = statement(
        Query::select()
            .column(("j", "title"))
            .expr_as(org("r"), "run_org")
            .expr_as(org("q"), "request_org")
            .expr_as(org("o"), "fee_org")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "client_course_requests"),
                "q",
                Expr::col(("q", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "id")).eq(uuid(id))),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[test]
fn draft_scope_includes_attendance_curriculum_and_readiness() {
    let (sql, _) = statement(&draft_query("run-key", "time-key".into()));
    assert!(!sql.0.contains("run-key") && !sql.0.contains("time-key"));
    for field in [
        "course_attendance",
        "curriculum_course_id",
        "course_readiness_settings",
        "course_feedback",
        "company_platform",
        "starts_at",
    ] {
        assert!(sql.0.contains(field));
    }
}
