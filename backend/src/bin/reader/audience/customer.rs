use crate::commands::{selected_uuid, uid};
use crate::reader_scope::{grant, teaching_role};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists(table: (&'static str, &'static str), alias: &'static str, condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(table, alias)
            .and_where(condition)
            .take(),
    )
}
fn col(table: &'static str, name: &'static str) -> Expr {
    Expr::col((table, name))
}
fn now() -> Expr {
    Func::cust("statement_timestamp").into()
}
fn membership(table: &'static str, schema: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), "x")
        .take()
}
pub(super) fn reader_customer_jobs() -> SelectStatement {
    let owned = membership("reader_job_owners", "private")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            col("m", "organisation_id").equals(("x", "organisation_id")),
        )
        .and_where(col("x", "job_id").equals(("j", "id")))
        .take();
    let released = membership("reader_teacher_jobs", "private")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id").equals(("x", "id")),
        )
        .and_where(col("x", "id").equals(("j", "id")))
        .and_where(col("c", "lecturer_id").eq(uid()))
        .and_where(col("c", "status").eq("confirmed"))
        .and_where(selected_uuid(col("c", "id"), "luminovia.released_claims"))
        .take();
    Query::select()
        .column(("j", "id"))
        .from_as(("public", "jobs"), "j")
        .and_where(
            grant("jobs.manage")
                .or(exists(
                    ("private", "installation_identity"),
                    "i",
                    col("i", "edition").eq("internal"),
                )
                .and(Expr::exists(owned)))
                .or(Expr::exists(released)),
        )
        .take()
}
pub(super) fn reader_customer_runs() -> SelectStatement {
    let managed = exists(
        ("private", "reader_grants"),
        "g",
        col("g", "permission").is_in(["jobs.manage", "courses.manage"]),
    );
    let dashboard = exists(
        ("private", "dashboard_memberships"),
        "m",
        col("m", "organisation_id").equals(("r", "organisation_id")),
    );
    let has_job = Expr::exists(
        membership("jobs", "public")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_customer_jobs"),
                "j",
                col("j", "id").equals(("x", "id")),
            )
            .and_where(col("x", "course_run_id").equals(("r", "id")))
            .take(),
    );
    let instructor = col("i", "edition")
        .ne("internal")
        .and(teaching_role())
        .and(
            exists(
                ("private", "reader_company_blocks"),
                "b",
                col("b", "organisation_id").equals(("r", "organisation_id")),
            )
            .not(),
        )
        .and(Expr::exists(
            membership("academy_course_instructors", "private")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    col("c", "id").equals(("x", "claim_id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "jobs"),
                    "j",
                    col("j", "id").equals(("c", "job_id")),
                )
                .and_where(col("x", "instructor_id").eq(uid()))
                .and_where(col("x", "course_id").equals(("r", "id")))
                .and_where(col("x", "released_at").is_null())
                .and_where(col("j", "course_run_id").equals(("r", "id")))
                .and_where(col("c", "lecturer_id").eq(uid()))
                .and_where(col("c", "status").eq("confirmed"))
                .take(),
        ));
    let enrolment = Expr::exists(
        membership("course_enrolments", "public")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                col("u", "user_id")
                    .equals(("x", "user_id"))
                    .and(col("u", "role").eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                col("m", "user_id")
                    .equals(("x", "user_id"))
                    .and(col("m", "organisation_id").equals(("r", "organisation_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                col("o", "id")
                    .equals(("m", "organisation_id"))
                    .and(col("o", "archived_at").is_null()),
            )
            .and_where(col("x", "course_run_id").equals(("r", "id")))
            .and_where(col("x", "user_id").eq(uid()))
            .and_where(col("m", "status").eq("active"))
            .and_where(col("x", "status").is_in(["enrolled", "completed"]))
            .take(),
    );
    let premium = col("i", "edition")
        .eq("internal")
        .and(exists(
            ("private", "platform_lms_settings"),
            "s",
            col("s", "singleton").and(col("s", "enabled")),
        ))
        .and(exists(
            ("private", "company_premium_settings"),
            "s",
            col("s", "organisation_id")
                .equals(("r", "organisation_id"))
                .and(col("s", "enabled"))
                .and(col("s", "activation")),
        ));
    let commit = col("x", "terms").binary(PgBinOper::CastJsonField, "release_commit");
    let modules = col("x", "terms")
        .binary(PgBinOper::GetJsonField, "modules")
        .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let licence = col("i", "edition").ne("internal").and(Expr::exists(
        membership("installation_verified_licence", "private")
            .join_as(
                JoinType::InnerJoin,
                ("private", "academy_course_access"),
                "a",
                col("a", "installation_id").equals(("x", "installation_id")),
            )
            .and_where(col("x", "installation_id").equals(("i", "installation_id")))
            .and_where(col("x", "starts_at").lte(now()))
            .and_where(now().lt(col("x", "grace_until")))
            .and_where(commit.eq(col("a", "release_commit")))
            .and_where(Expr::from(Func::coalesce([modules, Expr::val(false)])))
            .take(),
    ));
    Query::select()
        .column(("r", "id"))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .and_where(
            managed
                .or(dashboard)
                .or(has_job)
                .or(instructor)
                .or(enrolment.and(premium.or(licence))),
        )
        .take()
}
