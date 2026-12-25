use super::Projection;
use crate::{
    commands::uid,
    reader_scope::{grant, operational},
};
use sea_query::{
    Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("control_actor", actor()),
    built_view!("control_exceptions", exceptions()),
    built_view!("control_jobs_v2", jobs()),
    built_view!("control_job_times", job_times()),
    built_view!("control_taken", taken()),
    built_view!("control_material", material()),
    built_view!("control_cancellations", cancellations()),
    built_view!("control_tasks", tasks()),
    built_view!("control_requests", requests()),
    built_view!("control_contracts", contracts()),
    built_view!("control_qualifications", qualifications()),
    built_view!("control_slots", slots()),
    built_view!("control_preparation", preparation()),
    built_view!("control_feedback", feedback()),
];

fn allowed(scope: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "control_actor"))
            .and_where(scope)
            .take(),
    )
}

fn jobs_allowed() -> Expr {
    allowed(Expr::col("jobs"))
}

fn courses_allowed() -> Expr {
    allowed(Expr::col("jobs").and(Expr::col("courses")))
}

fn actor() -> SelectStatement {
    let internal = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("edition").eq("internal"))
            .take(),
    );
    Query::select()
        .column(("p", "time_zone"))
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("contracts.read"), "contracts")
        .expr_as(grant("qualifications.verify"), "qualifications")
        .expr_as(grant("finance.manage").and(internal), "exceptions")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(operational())
        .take()
}

fn exceptions() -> SelectStatement {
    let active_invoice = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "invoice_items"), "i")
            .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("i", "active")))
            .take(),
    );
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "approved_at"),
            ("a", "request_id"),
            ("j", "title"),
            ("p", "display_name"),
        ])
        .from_as(("private", "invoice_exception_approvals"), "a")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(allowed(Expr::col("exceptions")))
        .and_where(Expr::col(("a", "revoked_at")).is_null())
        .and_where(active_invoice.not())
        .take()
}

fn jobs() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "title"),
            ("j", "customer_name"),
            ("j", "capacity"),
        ])
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "status")).eq("published"))
        .and_where(jobs_allowed())
        .take()
}

fn job_times() -> SelectStatement {
    Query::select()
        .columns([("s", "job_id"), ("s", "starts_at")])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "control_jobs_v2"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .take()
}

fn taken() -> SelectStatement {
    Query::select()
        .column("job_id")
        .from(("public", "job_claims"))
        .and_where(Expr::col("status").eq("confirmed"))
        .and_where(jobs_allowed())
        .take()
}

fn material() -> SelectStatement {
    let clean = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "documents"), "d")
            .and_where(Expr::col(("d", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .take(),
    );
    Query::select()
        .columns([("j", "id"), ("j", "title"), ("s", "starts_at")])
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .and_where(jobs_allowed())
        .and_where(clean.not())
        .take()
}

fn cancellations() -> SelectStatement {
    Query::select()
        .column(("c", "id"))
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "title"),
            ("c", "lecturer_id"),
            ("e", "event_type"),
            ("e", "created_at"),
        ])
        .from_as(("public", "claim_events"), "e")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("e", "event_type")).is_in(["cancelled", "substituted_out"]))
        .and_where(jobs_allowed())
        .take()
}

fn tasks() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "title"),
            ("t", "due_at"),
            ("t", "state"),
            ("t", "assignee_id"),
        ])
        .from_as(("private", "work_visible"), "t")
        .and_where(jobs_allowed())
        .and_where(Expr::col(("t", "state")).is_in(["open", "doing"]))
        .take()
}

fn requests() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("o", "name")])
        .expr_as(
            Expr::col(("r", "payload")).binary(PgBinOper::CastJsonField, "title"),
            "title",
        )
        .columns([("r", "status"), ("r", "job_id"), ("r", "created_at")])
        .from_as(("private", "client_course_requests"), "r")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .and_where(jobs_allowed())
        .take()
}

fn contracts() -> SelectStatement {
    Query::select()
        .columns(["id", "user_id", "expires_at"])
        .from(("public", "contracts"))
        .and_where(Expr::col("status").eq("active"))
        .and_where(Expr::col("revoked_at").is_null())
        .and_where(allowed(Expr::col("jobs").and(Expr::col("contracts"))))
        .take()
}

fn qualifications() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "user_id"),
            ("t", "topic_id"),
            ("topic", "label_de"),
            ("topic", "label_en"),
            ("t", "valid_until"),
        ])
        .from_as(("public", "lecturer_topics"), "t")
        .join_as(
            InnerJoin,
            ("public", "topics"),
            "topic",
            Expr::col(("topic", "id")).equals(("t", "topic_id")),
        )
        .and_where(Expr::col(("t", "verified")))
        .and_where(allowed(Expr::col("jobs").and(Expr::col("qualifications"))))
        .take()
}

fn slots() -> SelectStatement {
    Query::select()
        .columns(["course_run_id", "starts_at"])
        .from(("public", "course_sessions"))
        .and_where(courses_allowed())
        .take()
}

fn preparation() -> SelectStatement {
    Query::select()
        .columns(["run_id", "done", "client_visible"])
        .from(("private", "course_preparation_items"))
        .and_where(courses_allowed())
        .take()
}

fn feedback() -> SelectStatement {
    Query::select()
        .columns(["run_id", "rating"])
        .from(("private", "course_feedback"))
        .and_where(courses_allowed())
        .take()
}

#[test]
fn control_scopes_keep_permissions_and_correlations() {
    use sea_query::PostgresQueryBuilder;
    let sql = material().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""d"."job_id" = "j"."id""#));
    assert!(sql.contains("NOT EXISTS"));
    let sql = contracts().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""jobs" AND "contracts""#));
}
