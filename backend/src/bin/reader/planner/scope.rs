use crate::commands::{path, uid};
use crate::reader_scope::{grant, role};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn company_job(job_id: Expr) -> Expr {
    role("client").and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_job_owners"), "owner")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "dm",
                Expr::col(("dm", "organisation_id")).equals(("owner", "organisation_id")),
            )
            .and_where(Expr::col(("owner", "job_id")).eq(job_id))
            .take(),
    ))
}

pub(super) fn planner_runs() -> SelectStatement {
    let same_template = Expr::col(("t", "owner_organisation_id"))
        .is_null()
        .or(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")));
    let template_visible = Expr::col(("a", "manager")).or(same_template.and(
        Expr::col(("a", "teacher"))
            .or(Expr::col(("a", "learner")))
            .or(Expr::col(("a", "client"))),
    ));
    let confirmed_run = Expr::exists(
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
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "template_id"),
            ("r", "time_zone"),
            ("t", "title"),
            ("o", "name"),
        ])
        .from_as(("private", "delivery_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_customer_runs"),
            "released",
            Expr::col(("released", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "id"))
                .and(Expr::col(("r", "published")).or(confirmed_run))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id"))
                .equals(("r", "template_id"))
                .and(template_visible),
        )
        .and_where(path().eq("/rpc/calendar_course_runs"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational"))
                .take(),
        ))
        .and_where(
            Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))
                .or(Expr::col(("a", "client")).or(Expr::col(("a", "learner"))))),
        )
        .take()
}
pub(super) fn planner_course_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "course_run_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "planner_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
pub(super) fn planner_course_topics() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "template_id"),
            ("l", "topic_id"),
            ("t", "label_de"),
            ("t", "label_en"),
        ])
        .from_as(("public", "course_template_topics"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("l", "topic_id")),
        )
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "planner_runs"), "r")
                .and_where(Expr::col(("r", "template_id")).equals(("l", "template_id")))
                .and_where(Expr::col(("r", "title")).is_not_null())
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational"))
                .take(),
        ))
        .take()
}
pub(super) fn planner_course_lecturers() -> SelectStatement {
    let company = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    Query::select()
        .distinct()
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .columns([("c", "lecturer_id"), ("p", "display_name")])
        .from_as(("private", "planner_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(
            grant("courses.manage")
                .or(grant("jobs.manage"))
                .or(company)
                .or(Expr::col(("c", "lecturer_id"))
                    .eq(uid())
                    .and(crate::reader_scope::teaching_role())),
        )
        .take()
}
pub(super) fn planner_metadata() -> SelectStatement {
    let access = Expr::col(("access", "id")).is_not_null();
    let course_run = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_customer_runs"), "u")
            .and_where(Expr::col(("u", "id")).equals(("r", "id")))
            .take(),
    )
    .and(
        grant("courses.manage")
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_lms_clients"), "x")
                    .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ))
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "dashboard_memberships"), "m")
                    .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ))
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "delivery_scope"), "v")
                    .and_where(Expr::col(("v", "id")).equals(("r", "id")))
                    .and_where(Expr::col(("v", "teacher")))
                    .take(),
            )),
    );
    let confirmed_claim = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    let any_confirmed_claim = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    let staff = crate::reader_scope::teaching_role().or(role("admin")
        .and(grant("jobs.manage"))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_installation"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        )));
    let unblocked = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_unblocked_jobs"), "visible")
            .and_where(Expr::col(("visible", "id")).equals(("j", "id")))
            .take(),
    );
    let lecturer_access = unblocked.and(staff).and(confirmed_claim);
    let company_access = company_job(Expr::col(("j", "id")))
        .and(any_confirmed_claim)
        .and(
            Expr::col(("r", "id"))
                .is_null()
                .or(Expr::col(("r", "archived_at")).is_null()),
        );
    Query::select()
        .columns([("j", "id"), ("j", "title")])
        .expr_as(
            Expr::case(course_run, Expr::col(("r", "id"))),
            "course_run_id",
        )
        .expr_as(
            Expr::case(access.clone(), Expr::col(("r", "organisation_id"))),
            "organisation_id",
        )
        .expr_as(
            Expr::case(access.clone(), Expr::col(("o", "name"))),
            "organisation_name",
        )
        .expr_as(
            Expr::case(
                access.and(Expr::col(("o", "name")).is_null()),
                Expr::col(("j", "customer_name")),
            ),
            "customer_name_fallback",
        )
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_customer_jobs"),
            "access",
            Expr::col(("access", "id")).equals(("j", "id")),
        )
        .and_where(lecturer_access.or(company_access))
        .take()
}
pub(super) fn planner_topics() -> SelectStatement {
    let links = Query::select()
        .column("topic_id")
        .from(("public", "job_requirements"))
        .and_where(Expr::col("job_id").equals(("m", "id")))
        .union(
            UnionType::Distinct,
            Query::select()
                .column("topic_id")
                .from(("public", "course_template_topics"))
                .and_where(Expr::col("template_id").equals(("r", "template_id")))
                .take(),
        )
        .take();
    Query::select()
        .columns([("m", "id")])
        .expr_as(Expr::col(("t", "id")), "topic_id")
        .columns([("t", "label_de"), ("t", "label_en")])
        .from_as(("private", "planner_metadata"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("m", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_lateral(JoinType::InnerJoin, links, "link", Expr::val(true))
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("link", "topic_id")),
        )
        .take()
}
