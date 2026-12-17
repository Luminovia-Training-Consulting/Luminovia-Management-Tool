//! Read facts for Academy reporting, course chat, and timetables.
use sea_query::{Expr, ExprTrait, Func, JoinType::*, Query, SelectStatement};

fn one() -> Expr {
    Expr::val(1)
}
fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
}
fn anti(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::not(Expr::exists(
        Query::select()
            .expr(one())
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    ))
}
fn blocked(org: Expr, actor: Expr) -> Expr {
    anti(
        ("private", "company_lecturer_blocks"),
        "b",
        Expr::col(("b", "organisation_id"))
            .eq(org)
            .and(Expr::col(("b", "lecturer_id")).eq(actor))
            .and(Expr::col(("b", "blocked"))),
    )
}
fn client_membership(org: Expr, actor: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "client_organisation_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).eq(org))
            .and_where(Expr::col(("m", "user_id")).eq(actor))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .take(),
    )
}
fn teacher_assignment(run: Expr, actor: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("private", "academy_course_instructors"), "i")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("i", "claim_id"))
                    .and(Expr::col(("c", "lecturer_id")).eq(actor.clone()))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id"))
                    .equals(("c", "job_id"))
                    .and(Expr::col(("j", "course_run_id")).eq(run.clone())),
            )
            .and_where(Expr::col(("i", "course_id")).eq(run))
            .and_where(Expr::col(("i", "instructor_id")).eq(actor))
            .and_where(Expr::col(("i", "released_at")).is_null())
            .take(),
    )
}

pub(super) fn academy_reporting_course() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .expr_as(Expr::col(("a", "courses")), "manager")
        .from_as(("private", "academy_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "course_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(crate::commands::path().eq("/rpc/academy_course_participation_report"))
        .and_where(Expr::exists(
            Query::select()
                .expr(one())
                .from_as(("private", "reader_installation"), "i")
                .and_where(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))
                .and_where(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                .take(),
        ))
        .and_where(
            Expr::col(("a", "courses"))
                .or(Expr::col(("a", "client")).and(client_membership(
                    Expr::col(("o", "id")),
                    Expr::col(("a", "id")),
                )))
                .or(Expr::col(("a", "teacher"))
                    .and(blocked(Expr::col(("o", "id")), Expr::col(("a", "id"))))
                    .and(teacher_assignment(
                        Expr::col(("r", "id")),
                        Expr::col(("a", "id")),
                    ))),
        )
        .take()
}

pub(super) fn academy_reporting_people() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "user_id"),
            ("e", "status"),
            ("p", "display_name"),
            ("p", "luminovia_user_id"),
        ])
        .from_as(("private", "academy_reporting_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .and_where(
            Expr::col(("r", "manager")).or(Expr::col(("p", "active"))
                .and(Expr::exists(
                    Query::select()
                        .expr(one())
                        .from_as(("public", "user_roles"), "u")
                        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                        .and_where(Expr::col(("u", "role")).eq("participant"))
                        .take(),
                ))
                .and(Expr::exists(
                    Query::select()
                        .expr(one())
                        .from_as(("private", "company_participant_memberships"), "m")
                        .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
                        .and_where(
                            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .and_where(Expr::col(("m", "status")).eq("active"))
                        .take(),
                ))),
        )
        .take()
}

pub(super) fn academy_reporting_attendance() -> SelectStatement {
    Query::select()
        .columns([("a", "user_id"), ("a", "register_status"), ("a", "state")])
        .from_as(("private", "academy_reporting_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "academy_reporting_people"),
            "p",
            Expr::col(("p", "user_id")).equals(("a", "user_id")),
        )
        .take()
}
pub(super) fn academy_reporting_completion() -> SelectStatement {
    Query::select()
        .columns([("c", "user_id"), ("c", "revoked_at")])
        .from_as(("private", "academy_reporting_course"), "r")
        .join_as(
            InnerJoin,
            ("private", "course_completion_records"),
            "c",
            Expr::col(("c", "run_id")).equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "academy_reporting_people"),
            "p",
            Expr::col(("p", "user_id")).equals(("c", "user_id")),
        )
        .take()
}
pub(super) fn academy_reporting_sessions() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .from_as(("private", "academy_reporting_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .take()
}

pub(super) fn academy_chat_course() -> SelectStatement {
    Query::select()
        .columns([("r", "id")])
        .expr_as(Expr::col(("o", "id")), "organisation_id")
        .column(("t", "title"))
        .expr_as(Expr::col(("a", "id")), "actor_id")
        .column(("i", "edition"))
        .expr_as(Expr::val(true), "premium")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "reader_identity"),
            "a",
            Expr::val(true),
        )
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(
            Expr::col(("r", "id")).eq(crate::commands::setting_uuid("luminovia.academy_course")),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(crate::reader_scope::grant("courses.manage"))
        .and_where(crate::commands::path().eq("/rpc/academy_ensure_course_chat"))
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .and(Expr::col(("i", "enabled")))
                .and(Expr::exists(
                    Query::select()
                        .expr(one())
                        .from_as(("private", "company_premium_settings"), "p")
                        .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
                        .and_where(Expr::col(("p", "enabled")))
                        .and_where(Expr::col(("p", "activation")))
                        .take(),
                ))
                .or(Expr::col(("i", "edition"))
                    .ne("internal")
                    .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                    .and(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))
                    .and(now().gte(Expr::col(("i", "starts_at"))))
                    .and(now().lt(Expr::col(("i", "expires_at"))))),
        )
        .take()
}

pub(super) fn academy_chat_seed() -> SelectStatement {
    let mut learners = Query::select()
        .column(("e", "user_id"))
        .from_as(("private", "academy_chat_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::exists(
            Query::select()
                .expr(one())
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("participant"))
                .take(),
        ))
        .take();
    let internal_teachers = Query::select()
        .column(("c", "lecturer_id"))
        .from_as(("private", "academy_chat_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("r", "edition")).eq("internal"))
        .and_where(Expr::exists(
            Query::select()
                .expr(one())
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .and_where(blocked(
            Expr::col(("r", "organisation_id")),
            Expr::col(("p", "id")),
        ))
        .take();
    let external_teachers = Query::select()
        .column(("h", "instructor_id"))
        .from_as(("private", "academy_chat_course"), "r")
        .join_as(
            InnerJoin,
            ("private", "academy_course_instructors"),
            "h",
            Expr::col(("h", "course_id"))
                .equals(("r", "id"))
                .and(Expr::col(("h", "released_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("h", "claim_id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("h", "instructor_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("r", "edition")).ne("internal"))
        .and_where(Expr::exists(
            Query::select()
                .expr(one())
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in([
                    "lecturer",
                    "senior_lecturer",
                    "admin",
                    "owner",
                    "management",
                ]))
                .take(),
        ))
        .take();
    learners
        .union(sea_query::UnionType::Distinct, internal_teachers)
        .union(sea_query::UnionType::Distinct, external_teachers)
        .take()
}

pub(super) fn academy_timetable_slots() -> SelectStatement {
    let teacher = teacher_assignment(Expr::col(("r", "id")), Expr::col(("a", "id")));
    let participant = Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "user_roles"), "ur")
            .and_where(Expr::col(("ur", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("ur", "role")).eq("participant"))
            .take(),
    )
    .and(Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("private", "company_participant_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .take(),
    ))
    .and(Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    ));
    Query::select()
        .expr_as(Expr::col(("s", "id")), "session_id")
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .expr_as(Expr::col(("t", "title")), "course_title")
        .columns([
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("r", "time_zone"),
            ("r", "venue"),
            ("r", "delivery_type"),
        ])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("s", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(crate::commands::path().eq("/rpc/academy_timetable"))
        .and_where(Expr::from(
            Func::cust("pg_catalog.isfinite").arg(Expr::col(("s", "starts_at"))),
        ))
        .and_where(Expr::from(
            Func::cust("pg_catalog.isfinite").arg(Expr::col(("s", "ends_at"))),
        ))
        .and_where(
            Expr::col(("a", "courses"))
                .or(Expr::col(("a", "teacher"))
                    .and(blocked(Expr::col(("o", "id")), Expr::col(("a", "id"))))
                    .and(teacher))
                .or(Expr::col(("a", "client")).and(client_membership(
                    Expr::col(("o", "id")),
                    Expr::col(("a", "id")),
                )))
                .or(participant),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn reporting_and_timetable_keep_scoped_facts() {
        let report = academy_reporting_course().to_string(PostgresQueryBuilder);
        let seed = academy_chat_seed().to_string(PostgresQueryBuilder);
        let slots = academy_timetable_slots().to_string(PostgresQueryBuilder);
        assert!(report.contains("academy_course_participation_report"));
        assert!(report.contains("company_lecturer_blocks"));
        assert!(seed.contains("academy_course_instructors"));
        assert!(slots.contains("academy_timetable"));
        assert!(slots.contains("course_enrolments"));
    }
}
