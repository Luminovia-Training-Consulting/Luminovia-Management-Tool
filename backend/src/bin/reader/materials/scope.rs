use crate::commands::{path, setting_uuid, uid};
use crate::reader_scope::{grant, teaching_role};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
fn exists(q: SelectStatement) -> Expr {
    Expr::exists(q)
}
pub(super) fn reader_materials_scope() -> SelectStatement {
    let teacher_claim = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(teaching_role())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_company_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not(),
            )
            .and_where(
                Expr::col(("i", "edition")).eq("internal").or(exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "academy_course_instructors"), "t")
                        .and_where(Expr::col(("t", "course_id")).equals(("r", "id")))
                        .and_where(Expr::col(("t", "claim_id")).equals(("c", "id")))
                        .and_where(Expr::col(("t", "instructor_id")).eq(uid()))
                        .and_where(Expr::col(("t", "released_at")).is_null())
                        .take(),
                )),
            )
            .take(),
    );
    let learner = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("e", "user_id")).eq(uid()))
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    );
    let installation_premium = exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(Expr::col(("p", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("p", "enabled")))
            .and_where(Expr::col(("p", "activation")))
            .take(),
    );
    let licensed_modules = Expr::col(("l", "terms"))
        .binary(PgBinOper::GetJsonField, "modules")
        .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let premium = Expr::col(("i", "edition"))
        .eq("internal")
        .and(installation_premium)
        .or(Expr::col(("i", "edition"))
            .ne("internal")
            .and(Func::coalesce([licensed_modules, Expr::val(false)])));
    let fenced = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_fenced_runs"), "f")
            .and_where(Expr::col(("f", "id")).equals(("r", "id")))
            .take(),
    );
    let allowed = Expr::col(("r", "id"))
        .eq(setting_uuid("luminovia.materials_run"))
        .or(path().eq("/rpc/course_curriculum_catalogue").and(
            Expr::col(("r", "published")).and(
                Expr::col(("r", "organisation_id")).eq(Expr::from(
                    Query::select()
                        .column("organisation_id")
                        .from_as(("public", "course_runs"), "origin")
                        .and_where(
                            Expr::col(("origin", "id")).eq(setting_uuid("luminovia.materials_run")),
                        )
                        .take(),
                )),
            ),
        ));
    let now = || Func::cust("statement_timestamp");
    let identity = exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational").or(Expr::col("participant")))
            .take(),
    );
    let internal = Expr::col(("i", "edition")).eq("internal");
    let external_access = Expr::col(("i", "edition"))
        .ne("internal")
        .and(Expr::col(("l", "starts_at")).lte(now()))
        .and(Expr::col(("l", "grace_until")).gt(now()))
        .and(
            Expr::col(("l", "terms"))
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(Expr::col(("a", "release_commit"))),
        );
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("i", "edition")])
        .expr_as(grant("courses.manage"), "manager")
        .expr_as(teacher_claim, "teacher")
        .expr_as(learner, "learner")
        .expr_as(premium, "premium")
        .expr_as(
            internal
                .clone()
                .or(Expr::col(("l", "expires_at")).gt(now())),
            "writable",
        )
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            Expr::col(("s", "singleton")).equals(("i", "singleton")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(fenced.not())
        .and_where(identity)
        .and_where(
            internal
                .and(Expr::col(("s", "enabled")))
                .or(external_access),
        )
        .and_where(allowed)
        .take()
}
pub(super) fn materials_course() -> SelectStatement {
    Query::select()
        .column(("s", Asterisk))
        .expr_as(
            Expr::col(("s", "teacher")).or(Expr::col(("s", "manager"))),
            "staff",
        )
        .from_as(("private", "reader_materials_scope"), "s")
        .and_where(
            Expr::col(("s", "teacher"))
                .or(Expr::col(("s", "manager")).or(Expr::col(("s", "learner")))),
        )
        .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.materials_run")))
        .take()
}
