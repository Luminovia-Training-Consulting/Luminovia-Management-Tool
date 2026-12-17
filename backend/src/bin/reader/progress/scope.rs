use crate::{
    commands::{path, setting_uuid, uid},
    reader_scope::grant,
};
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

const STATUS: &str = "/rpc/course_completion_status";
const ACTION: &str = "/rpc/course_completion_policy_action";
const COMPLETION: [&str; 3] = [STATUS, ACTION, "/rpc/course_completion_policy"];

fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    )
}
fn now() -> Expr {
    Func::cust("pg_catalog.statement_timestamp").into()
}
fn internal() -> Expr {
    Expr::col(("i", "edition")).eq("internal")
}
fn premium() -> Expr {
    let company = exists(
        ("private", "profile_premium"),
        "premium",
        Expr::col(("premium", "id")).equals(("s", "organisation_id")),
    );
    let modules = Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let licensed = internal()
        .not()
        .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
        .and(Expr::col(("i", "starts_at")).lte(now()))
        .and(now().lt(Expr::col(("i", "grace_until"))))
        .and(Func::coalesce([modules, Expr::val(false)]));
    internal().and(company).or(licensed)
}
pub(super) fn progress_scope() -> SelectStatement {
    let route = Expr::case(
        path().is_in([
            "/rpc/course_workspace_action",
            "/rpc/academy_learning_action",
        ]),
        STATUS,
    )
    .finally(path());
    let staff = exists(
        ("private", "reader_roles"),
        "roles",
        Expr::col(("roles", "role")).is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]),
    );
    let fenced = exists(
        ("private", "reader_fenced_runs"),
        "f",
        Expr::col(("f", "id")).equals(("s", "id")),
    );
    Query::select()
        .columns(
            [
                "id",
                "organisation_id",
                "manager",
                "teacher",
                "client",
                "learner",
            ]
            .map(|f| ("s", f)),
        )
        .expr_as(uid(), "actor")
        .expr_as(setting_uuid("luminovia.progress_user"), "subject")
        .expr_as(route, "route")
        .expr_as(internal(), "internal")
        .expr_as(
            internal().or(now().lt(Expr::col(("i", "expires_at")))),
            "writable",
        )
        .expr_as(premium(), "premium")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(staff, "staff")
        .columns([("t", "title"), ("r", "time_zone")])
        .expr_as(Expr::col(("p", "locale")).cast_as("text"), "locale")
        .from_as(("private", "delivery_scope"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(uid()),
        )
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.progress_run")))
        .and_where(
            Expr::col(("s", "manager"))
                .or(Expr::col(("s", "teacher")))
                .or(Expr::col(("s", "client")))
                .or(Expr::col(("s", "learner"))),
        )
        .and_where(internal().not().or(Expr::col(("i", "enabled"))))
        .and_where(fenced.not())
        .take()
}
pub(super) fn progress_context() -> SelectStatement {
    let s = |field: &'static str| Expr::col(("s", field));
    let stats = s("route")
        .is_in([
            "/rpc/course_statistics",
            "/rpc/course_statistics_with_attendance_filter",
        ])
        .and(s("internal"))
        .and(s("manager").or(s("client")));
    let closeout = s("route")
        .is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"])
        .and(s("internal"))
        .and(s("manager"))
        .and(s("premium"))
        .and(s("route").eq("/rpc/course_closeout").or(s("jobs")));
    let own = s("route")
        .eq(STATUS)
        .and(s("learner"))
        .and(s("subject").equals(("s", "actor")));
    let active = exists(
        ("public", "organisations"),
        "o",
        Expr::col(("o", "id"))
            .equals(("s", "organisation_id"))
            .and(Expr::col(("o", "archived_at")).is_null()),
    );
    let completion = s("route")
        .is_in(COMPLETION)
        .and(s("premium"))
        .and(s("manager").or(s("teacher")).or(own))
        .and(s("route").ne(ACTION).or(s("writable")))
        .and(active);
    Query::select()
        .column(("s", Asterisk))
        .from_as(("private", "progress_scope"), "s")
        .and_where(stats.or(closeout).or(completion))
        .take()
}
pub(super) fn progress_members() -> SelectStatement {
    let participant = exists(
        ("public", "user_roles"),
        "u",
        Expr::col(("u", "user_id"))
            .equals(("p", "id"))
            .and(Expr::col(("u", "role")).eq("participant")),
    );
    let membership = exists(
        ("private", "company_participant_memberships"),
        "m",
        Expr::col(("m", "user_id"))
            .equals(("p", "id"))
            .and(Expr::col(("m", "organisation_id")).equals(("c", "organisation_id")))
            .and(Expr::col(("m", "status")).eq("active")),
    );
    let active = Expr::col(("p", "active")).and(participant).and(membership);
    Query::select()
        .column(("e", "user_id"))
        .expr_as(Expr::col(("p", "display_name")), "name")
        .column(("e", "status"))
        .expr_as(
            Expr::col(("e", "course_completion_policy_version")),
            "policy_version",
        )
        .expr_as(active.clone(), "active")
        .from_as(("private", "progress_context"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .and_where(
            Expr::col(("c", "route"))
                .is_not_in(COMPLETION)
                .or(Expr::col(("p", "id")).equals(("c", "subject"))),
        )
        .and_where(Expr::col(("c", "manager")).or(active))
        .take()
}
pub(super) fn progress_subject() -> SelectStatement {
    Query::select()
        .columns(["user_id", "status", "policy_version", "active"].map(|f| ("m", f)))
        .expr_as(Expr::col(("c", "id")), "run_id")
        .from_as(("private", "progress_context"), "c")
        .join_as(
            InnerJoin,
            ("private", "progress_members"),
            "m",
            Expr::col(("m", "user_id")).equals(("c", "subject")),
        )
        .and_where(Expr::col(("c", "route")).is_in([STATUS, ACTION]))
        .take()
}
