use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn setting(name: &str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .arg(name)
        .arg(true)
        .into()
}
fn exists(q: SelectStatement) -> Expr {
    Expr::exists(q)
}
fn confirmed_run() -> SelectStatement {
    Query::select()
        .column(("j", "id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}
pub(super) fn start_meeting_target() -> SelectStatement {
    let lms = Query::select()
        .column("organisation_id")
        .from(("private", "reader_lms_clients"))
        .take();
    let instructors = Query::select()
        .column(("x", "course_id"))
        .from_as(("private", "academy_course_instructors"), "x")
        .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
        .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
        .and_where(Expr::col(("x", "instructor_id")).equals(("a", "id")))
        .and_where(Expr::col(("x", "released_at")).is_null())
        .take();
    let mut lecturers = confirmed_run();
    lecturers.and_where(Expr::col(("a", "internal")).or(exists(instructors)));
    let blocked = Query::select()
        .column(("b", "organisation_id"))
        .from_as(("private", "reader_company_blocks"), "b")
        .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
        .take();
    let premium = Query::select()
        .column(("s", "organisation_id"))
        .from_as(("private", "company_premium_settings"), "s")
        .and_where(Expr::col(("s", "organisation_id")).equals(("o", "id")))
        .and_where(Expr::col(("s", "enabled")).eq(true))
        .and_where(Expr::col(("s", "activation")).eq(true))
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("a", "internal")])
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
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("r", "delivery_type")).eq("online"))
        .and_where(Expr::col(("r", "id")).equals(("a", "target")))
        .and_where(
            Expr::col(("r", "id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "reader_customer_runs"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("a", "manager"))
                .eq(true)
                .or(Expr::col(("r", "organisation_id")).in_subquery(lms))
                .or(Expr::col(("a", "lecturer"))
                    .eq(true)
                    .and(exists(blocked).not())
                    .and(exists(lecturers))),
        )
        .and_where(
            (Expr::col(("a", "internal"))
                .eq(true)
                .and(Expr::col(("i", "enabled")).eq(true))
                .and(exists(premium)))
            .or(Expr::col(("a", "internal"))
                .eq(false)
                .and(
                    Expr::col(("i", "starts_at"))
                        .lte(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
                )
                .and(
                    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                        .lt(Expr::col(("i", "expires_at"))),
                )
                .and(Expr::col(("i", "installed_release")).equals(("i", "licensed_release")))
                .and(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))),
        )
        .and_where(setting("request.path").is_in([
            "/rpc/set_course_meeting_link",
            "/rpc/set_course_company_platform",
        ]))
        .take()
}
pub(super) fn start_meeting_times() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "start_meeting_target"),
            "t",
            Expr::col(("t", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
pub(super) fn start_meeting_scope() -> SelectStatement {
    let sessions = || {
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_sessions"), "s")
            .and_where(Expr::col(("s", "course_run_id")).equals(("t", "id")))
            .take()
    };
    let observed = || Expr::col(("pin", "observed"));
    let ends = || Expr::col(("s", "ends_at"));
    let ended = sessions()
        .and_where(ends().cast_as("text").eq(observed()))
        .take();
    let instant = Expr::from(
        Func::cust("NULLIF")
            .arg(Func::cust("NULLIF").arg(observed()).arg(""))
            .arg("unscheduled"),
    )
    .cast_as("timestamptz");
    let later = sessions().and_where(ends().gt(instant)).take();
    let matches = Expr::case(observed().eq("unscheduled"), exists(sessions()).not())
        .finally(exists(ended).and(exists(later).not()));
    let pin = Query::select()
        .expr_as(setting("luminovia.meeting_last_end"), "observed")
        .take();
    Query::select()
        .columns([("t", "id"), ("t", "organisation_id"), ("t", "internal")])
        .from_as(("private", "start_meeting_target"), "t")
        .join_lateral(JoinType::InnerJoin, pin, "pin", Expr::val(true))
        .and_where(matches.into())
        .take()
}
