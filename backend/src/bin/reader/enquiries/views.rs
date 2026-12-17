use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn intake_staff() -> SelectStatement {
    let manage = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("r", "permission")).eq("organisations.manage"))
        .take();
    Query::select()
        .expr_as(Expr::col(("p", "id")), "id")
        .expr_as(Expr::col(("p", "display_name")), "label")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(crate::commands::scalar_field(
            "catalogue_actor",
            "companies",
        ))
        .and_where(Expr::exists(manage))
        .take()
}

pub(super) fn intake_clients() -> SelectStatement {
    Query::select()
        .column("id")
        .expr_as(Expr::col("name"), "label")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(crate::commands::scalar_field(
            "catalogue_actor",
            "companies",
        ))
        .take()
}

pub(super) fn intake_templates() -> SelectStatement {
    let catalogue_access = Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(Expr::col("companies").and(Expr::col("courses")))
                .from(("private", "catalogue_actor"))
                .take()
                .into(),
        ),
    );
    Query::select()
        .column("id")
        .expr_as(Expr::col("title"), "label")
        .from(("public", "course_templates"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(catalogue_access)
        .take()
}

pub(super) fn intake_records() -> SelectStatement {
    let course_run: Expr = Expr::case(
        Expr::col(("a", "courses")),
        Expr::col(("e", "course_run_id")),
    )
    .finally(Expr::val(None::<String>).cast_as("uuid"))
    .into();
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "payload"),
            ("e", "status"),
            ("e", "version"),
            ("e", "updated_at"),
            ("e", "received_at"),
            ("e", "responsible_id"),
        ])
        .expr_as(Expr::col(("p", "display_name")), "responsible_name")
        .column(("e", "organisation_id"))
        .expr_as(course_run, "course_run_id")
        .from_as(("private", "website_enquiries"), "e")
        .join_as(
            JoinType::CrossJoin,
            ("private", "catalogue_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "responsible_id")),
        )
        .and_where(Expr::col(("a", "companies")))
        .take()
}

pub(super) fn intake_history() -> SelectStatement {
    Query::select()
        .columns([
            ("h", "id"),
            ("h", "enquiry_id"),
            ("h", "action"),
            ("h", "reason"),
        ])
        .expr_as(Expr::col(("p", "display_name")), "actor_name")
        .column(("h", "created_at"))
        .from_as(("private", "website_enquiry_events"), "h")
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("h", "actor_id")),
        )
        .and_where(crate::commands::scalar_field(
            "catalogue_actor",
            "companies",
        ))
        .take()
}

fn simple_fact(kind: &'static str, start: Expr, status: Expr) -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(kind), "kind")
        .expr_as(start, "starts_at")
        .expr_as(status, "status")
        .take()
}

pub(super) fn intake_detachment() -> SelectStatement {
    let mut course = simple_fact(
        "course",
        Expr::val(None::<String>).cast_as("timestamptz"),
        Expr::val(None::<String>),
    );
    let sessions = Query::select()
        .expr_as(Expr::val("session"), "kind")
        .expr_as(Expr::col(("s", "starts_at")), "starts_at")
        .expr_as(Expr::val(None::<String>), "status")
        .from_as(("public", "course_sessions"), "s")
        .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
        .take();
    let enrolment_inner = Query::select()
        .expr_as(Expr::val("enrolment"), "kind")
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "starts_at",
        )
        .expr_as(Expr::val(None::<String>), "status")
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
        .limit(1)
        .take();
    let enrolments = Query::select()
        .columns(["kind", "starts_at", "status"])
        .from_subquery(enrolment_inner, "enrolment")
        .take();
    let jobs = Query::select()
        .expr_as(Expr::val("job"), "kind")
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "starts_at",
        )
        .expr_as(Expr::col(("j", "status")).cast_as("text"), "status")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .take();
    let claim_inner = Query::select()
        .expr_as(Expr::val("claim"), "kind")
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "starts_at",
        )
        .expr_as(Expr::val(None::<String>), "status")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .limit(1)
        .take();
    let claims = Query::select()
        .columns(["kind", "starts_at", "status"])
        .from_subquery(claim_inner, "claim")
        .take();
    let lateral = course
        .union(sea_query::UnionType::All, sessions)
        .union(sea_query::UnionType::All, enrolments)
        .union(sea_query::UnionType::All, jobs)
        .union(sea_query::UnionType::All, claims)
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("r", "published")])
        .columns([("f", "kind"), ("f", "starts_at"), ("f", "status")])
        .from_as(("public", "course_runs"), "r")
        .join_lateral(JoinType::InnerJoin, lateral, "f", Expr::val(true))
        .and_where(
            Expr::col(("r", "id")).in_subquery(
                Query::select()
                    .column("course_run_id")
                    .from(("private", "intake_records"))
                    .take(),
            ),
        )
        .take()
}
