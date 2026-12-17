use crate::{
    commands::{scalar_field, uid},
    reader_scope::{grant, operational},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

fn teacher() -> Expr {
    let lecturer = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let blocked = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("b", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    );
    let instructor = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "academy_course_instructors"), "t")
            .and_where(Expr::col(("t", "course_id")).equals(("r", "id")))
            .and_where(Expr::col(("t", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("t", "instructor_id")).equals(("c", "lecturer_id")))
            .and_where(Expr::col(("t", "released_at")).is_null())
            .take(),
    );
    let assigned = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("i", "edition")).eq("internal").or(instructor))
            .take(),
    );
    lecturer.and(blocked.not()).and(assigned)
}

fn licensed() -> Expr {
    let now = Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "installation_identity"), "cap")
            .join_as(
                InnerJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("cap", "installation_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("cap", "installation_id")),
            )
            .and_where(Expr::col(("cap", "edition")).ne("internal"))
            .and_where(Expr::col(("l", "starts_at")).lte(now.clone()))
            .and_where(now.lt(Expr::col(("l", "grace_until"))))
            .and_where(
                Expr::col(("l", "terms"))
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .equals(("a", "release_commit")),
            )
            .take(),
    )
}

fn learner() -> Expr {
    let company = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "organisations"), "o")
            .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .take(),
    );
    let internal = Expr::col(("i", "edition")).eq("internal");
    let enabled = internal
        .clone()
        .and(Expr::col(("s", "enabled")))
        .or(internal.not().and(licensed()));
    let enrolled = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "user_id")).eq(uid()))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    );
    company.and(enabled).and(enrolled)
}

pub(super) fn delivery_scope() -> SelectStatement {
    let client = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "delivery_type"),
        ])
        .expr_as(grant("courses.manage"), "manager")
        .expr_as(client, "client")
        .expr_as(teacher(), "teacher")
        .expr_as(learner(), "learner")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            Expr::col(("s", "singleton")).equals(("i", "singleton")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(operational().or(scalar_field("reader_identity", "participant")))
        .take()
}

pub(super) fn delivery_runs() -> SelectStatement {
    let claimed = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .take(),
    );
    let offered = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(
                Expr::col(("j", "status"))
                    .is_in(["published", "filled"])
                    .or(claimed),
            )
            .take(),
    );
    let enrolled = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let published = Expr::col(("r", "id")).in_subquery(
        Query::select()
            .column("id")
            .from(("public", "course_runs"))
            .and_where(Expr::col("published"))
            .take(),
    );
    Query::select()
        .columns(
            [
                "id",
                "organisation_id",
                "delivery_type",
                "manager",
                "teacher",
                "learner",
            ]
            .map(|f| ("r", f)),
        )
        .columns([
            ("d", "revision"),
            ("d", "defaults"),
            ("d", "overrides_enabled"),
            ("l", "company_platform"),
        ])
        .expr_as(offered, "offered")
        .expr_as(enrolled, "enrolled")
        .expr_as(published, "published")
        .from_as(("private", "delivery_scope"), "r")
        .join_as(
            LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_meeting_links"),
            "l",
            Expr::col(("l", "course_run_id")).equals(("r", "id")),
        )
        .and_where(
            Expr::col(("r", "manager"))
                .or(Expr::col(("r", "teacher")))
                .or(Expr::col(("r", "learner")))
                .or(Expr::col(("r", "client"))),
        )
        .take()
}
