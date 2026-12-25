use crate::commands::{path, setting_uuid};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    UnionType, WithClause,
};

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}
fn one(schema: &'static str, relation: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, relation), alias)
        .take()
}
fn target_course_query() -> SelectStatement {
    let exp = Expr::col(("a", "expires_at"));
    let now = Func::cust("pg_catalog.statement_timestamp");
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "published"),
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
        ])
        .from_as(("private", "academy_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "course_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(
            Expr::col(("a", "courses")).and(
                path()
                    .eq("/rpc/academy_course_publication")
                    .or(Expr::from(now.clone()).lt(exp).and(
                        path()
                            .is_in([
                                "/rpc/academy_draft_schedule",
                                "/rpc/academy_publish_course",
                                "/rpc/academy_set_course_capacity",
                                "/rpc/academy_save_draft_schedule",
                            ])
                            .or(Expr::col(("a", "jobs")).and(path().is_in([
                                "/rpc/academy_course_instructor_candidates",
                                "/rpc/academy_assign_course_instructor",
                                "/rpc/academy_release_course_instructor",
                            ]))),
                    )),
            ),
        )
        .take()
}
pub(super) fn academy_target_course() -> SelectStatement {
    target_course_query()
}

pub(super) fn academy_target_draft() -> SelectStatement {
    let jobs = exists(
        one("public", "jobs", "j")
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let enrol = exists(
        one("public", "course_enrolments", "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let attend = exists(
        one("public", "course_sessions", "s")
            .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
            .and_where(
                exists(
                    one("private", "course_attendance", "a")
                        .and_where(Expr::col(("a", "session_id")).equals(("s", "id")))
                        .take(),
                )
                .or(exists(
                    one("private", "course_attendance_audit", "a")
                        .and_where(Expr::col(("a", "session_id")).equals(("s", "id")))
                        .take(),
                ))
                .or(exists(
                    one("private", "course_attendance_evidence", "a")
                        .and_where(Expr::col(("a", "session_id")).equals(("s", "id")))
                        .take(),
                )),
            )
            .take(),
    );
    Query::select()
        .column(("r", Asterisk))
        .columns([("d", "schedule_revision"), ("d", "learner_capacity")])
        .expr_as(jobs, "has_jobs")
        .expr_as(enrol, "has_enrolments")
        .expr_as(attend, "has_attendance")
        .from_as(("private", "academy_target_course"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_draft_requests"),
            "d",
            Expr::col(("d", "run_id")).equals(("r", "id")),
        )
        .and_where(path().is_in([
            "/rpc/academy_course_publication",
            "/rpc/academy_draft_schedule",
            "/rpc/academy_save_draft_schedule",
        ]))
        .take()
}
pub(super) fn academy_draft_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "academy_target_draft"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("d", "id")),
        )
        .and_where(
            Expr::col(("d", "published"))
                .not()
                .and(Expr::col(("d", "has_jobs")).not())
                .and(Expr::col(("d", "has_enrolments")).not())
                .and(Expr::col(("d", "has_attendance")).not()),
        )
        .and_where(path().is_in([
            "/rpc/academy_draft_schedule",
            "/rpc/academy_save_draft_schedule",
        ]))
        .take()
}
pub(super) fn academy_publication_rows() -> SelectStatement {
    let target = Query::select()
        .columns(["id", "organisation_id"])
        .from(("private", "academy_target_course"))
        .and_where(path().eq("/rpc/academy_publish_course"))
        .take();
    let mut base = Query::select()
        .expr_as(Expr::val("target").cast_as("text"), "kind")
        .from("target")
        .take();
    let session = Query::select()
        .expr_as(Expr::val("session"), "kind")
        .from_as("target", "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .limit(1)
        .take();
    let instructor = Query::select()
        .expr_as(Expr::val("instructor"), "kind")
        .from_as("target", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_instructors"),
            "i",
            Expr::col(("i", "course_id"))
                .equals(("r", "id"))
                .and(Expr::col(("i", "released_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("i", "claim_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("i", "instructor_id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id"))
                .equals(("c", "job_id"))
                .and(Expr::col(("j", "course_run_id")).equals(("r", "id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("i", "instructor_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
        )
        .and_where(
            exists(
                one("private", "company_lecturer_blocks", "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            )
            .not(),
        )
        .limit(1)
        .take();
    base.union(UnionType::All, session)
        .union(UnionType::All, instructor)
        .with_cte(materialized_target(target))
        .take()
}
pub(super) fn academy_capacity_rows() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(true), "occupied")
        .from_as(("private", "academy_target_course"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .and_where(path().eq("/rpc/academy_set_course_capacity"))
        .take()
}
pub(super) fn academy_candidates() -> SelectStatement {
    let assignment = Query::select()
        .column(("c", "id"))
        .from_as(("private", "academy_course_instructors"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("i", "claim_id")),
        )
        .and_where(Expr::col(("i", "course_id")).equals(("r", "id")))
        .and_where(Expr::col(("i", "instructor_id")).equals(("p", "id")))
        .and_where(Expr::col(("i", "released_at")).is_null())
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("p", "display_name")), "name")
        .expr_as(
            Expr::SubQuery(None, Box::new(assignment.into())),
            "assignment_id",
        )
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_target_course"),
            "r",
            Expr::val(true),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(exists(
            one("public", "user_roles", "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .and_where(
            exists(
                one("private", "company_lecturer_blocks", "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            )
            .not(),
        )
        .and_where(path().eq("/rpc/academy_course_instructor_candidates"))
        .take()
}
pub(super) fn academy_staff_target() -> SelectStatement {
    Query::select()
        .column(("r", Asterisk))
        .expr_as(Expr::col(("a", "id")), "actor_id")
        .expr_as(Expr::col(("a", "member_id")), "instructor_id")
        .column(("t", "title"))
        .expr_as(Expr::col(("o", "name")), "company_name")
        .expr_as(setting_uuid("luminovia.academy_claim"), "claim_id")
        .expr_as(setting_uuid("luminovia.academy_position"), "position_id")
        .expr_as(setting_uuid("luminovia.academy_request"), "request_id")
        .from_as(("private", "academy_target_course"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "run",
            Expr::col(("run", "id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("run", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "jobs")).and(path().is_in([
            "/rpc/academy_assign_course_instructor",
            "/rpc/academy_release_course_instructor",
        ])))
        .take()
}
pub(super) fn academy_staff_link() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "course_id"),
            ("i", "instructor_id"),
            ("i", "claim_id"),
            ("c", "job_id"),
            ("c", "status"),
            ("i", "released_at"),
        ])
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_instructors"),
            "i",
            Expr::col(("i", "course_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("i", "claim_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("i", "instructor_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id"))
                .equals(("c", "job_id"))
                .and(Expr::col(("j", "course_run_id")).equals(("t", "id"))),
        )
        .and_where(
            path()
                .eq("/rpc/academy_release_course_instructor")
                .and(Expr::col(("i", "claim_id")).equals(("t", "claim_id")))
                .or(path()
                    .eq("/rpc/academy_assign_course_instructor")
                    .and(Expr::col(("i", "instructor_id")).equals(("t", "instructor_id")))),
        )
        .take()
}
pub(super) fn academy_staff_profile() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .column(("p", "active"))
        .expr_as(
            exists(
                one("public", "user_roles", "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                    .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ),
            "teacher",
        )
        .expr_as(
            exists(
                one("private", "company_lecturer_blocks", "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("t", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            ),
            "blocked",
        )
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("t", "instructor_id")),
        )
        .take()
}
pub(super) fn academy_staff_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("t", "id")),
        )
        .and_where(path().eq("/rpc/academy_assign_course_instructor"))
        .take()
}

pub(super) fn academy_assignment_previous() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "course_id"),
            ("i", "instructor_id"),
            ("i", "claim_id"),
            ("c", "status"),
        ])
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_instructors"),
            "i",
            Expr::col(("i", "assigned_by"))
                .equals(("t", "actor_id"))
                .and(Expr::col(("i", "request_id")).equals(("t", "request_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("i", "claim_id")),
        )
        .and_where(path().eq("/rpc/academy_assign_course_instructor"))
        .take()
}
pub(super) fn academy_assignment_other_request() -> SelectStatement {
    Query::select()
        .column(("c", "id"))
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "lecturer_id"))
                .equals(("t", "instructor_id"))
                .and(Expr::col(("c", "idempotency_key")).equals(("t", "request_id"))),
        )
        .and_where(path().eq("/rpc/academy_assign_course_instructor"))
        .take()
}
fn materialized_target(target: SelectStatement) -> WithClause {
    WithClause::new()
        .cte(
            CommonTableExpression::new()
                .table_name("target")
                .materialized(true)
                .query(target)
                .to_owned(),
        )
        .to_owned()
}

pub(super) fn academy_staff_chat_facts() -> SelectStatement {
    let target = Query::select()
        .columns(["id", "instructor_id"])
        .from(("private", "academy_staff_target"))
        .and_where(path().eq("/rpc/academy_release_course_instructor"))
        .take();
    let mut base = Query::select()
        .expr_as(Expr::val("target").cast_as("text"), "kind")
        .from("target")
        .take();
    let assignment = Query::select()
        .expr_as(Expr::val("assignment"), "kind")
        .from_as("target", "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("t", "instructor_id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .limit(1)
        .take();
    let enrolment = Query::select()
        .expr_as(Expr::val("enrolment"), "kind")
        .from_as("target", "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("t", "id"))
                .and(Expr::col(("e", "user_id")).equals(("t", "instructor_id")))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .limit(1)
        .take();
    base.union(UnionType::All, assignment)
        .union(UnionType::All, enrolment)
        .with_cte(materialized_target(target))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn assignment_views_keep_route_and_staff_scope() {
        let sql = academy_target_course().to_string(PostgresQueryBuilder);
        assert!(sql.contains("academy_actor"));
        assert!(sql.contains("academy_course_publication"));
        let sql = academy_staff_chat_facts().to_string(PostgresQueryBuilder);
        assert!(sql.contains("course_enrolments"));
        assert!(sql.contains("UNION ALL"));
    }
}
