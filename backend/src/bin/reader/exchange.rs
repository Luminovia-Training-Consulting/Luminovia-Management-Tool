//! Course import review exposes display names, organization IDs and dates.
//! Contract and attachment checks are reserved for the dedicated writer.
use super::{
    Projection,
    commands::{Commands, allowed},
    reader_scope::grant,
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

#[path = "exchange/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("exchange_scope", scope()),
    built_view!("exchange_clients", clients()),
    built_view!("exchange_teachers", teachers()),
    built_view!("exchange_roster", roster(false)),
    built_view!("exchange_blocks", roster(true)),
    built_view!("exchange_templates", templates()),
    built_view!("exchange_runs", runs()),
    built_view!("exchange_jobs", jobs()),
    built_view!("exchange_labels", labels()),
    built_view!("exchange_requests", requests()),
    built_view!(
        "exchange_run_slots",
        slots("course_sessions", "course_run_id", "exchange_runs")
    ),
    built_view!(
        "exchange_job_slots",
        slots("job_sessions", "job_id", "exchange_jobs")
    ),
];

fn scope() -> SelectStatement {
    let roles = |roles: &[&'static str]| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(roles.iter().copied()))
                .take(),
        )
    };
    Query::select()
        .expr_as(
            roles(&["admin", "management"]).and(grant("courses.manage")),
            "staff",
        )
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(roles(&["client"]), "client")
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take()
}

pub(super) fn staff_jobs() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "exchange_scope"))
            .and_where(Expr::col("staff"))
            .and_where(Expr::col("jobs"))
            .take(),
    )
}
fn membership(company: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "dashboard_memberships"))
            .and_where(Expr::col("organisation_id").eq(company))
            .take(),
    )
}
fn visible_job() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_visible_jobs"))
            .and_where(Expr::col("id").equals(("j", "id")))
            .take(),
    )
}
fn clients() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(staff_jobs())
        .take()
}

// A company roster is not a filter on the platform-wide teacher picker.
fn teachers() -> SelectStatement {
    let teacher = Query::select()
        .expr(Expr::val(1))
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(staff_jobs())
        .and_where(Expr::exists(teacher))
        .take()
}
fn roster(blocks: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .columns(["organisation_id", "lecturer_id"])
        .and_where(staff_jobs());
    if blocks {
        query
            .from(("private", "company_lecturer_blocks"))
            .and_where(Expr::col("blocked"));
    } else {
        query.from(("private", "company_lecturers"));
    }
    query
}
fn templates() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "title")])
        .expr_as(Expr::col(("t", "owner_organisation_id")), "organisation_id")
        .from_as(("public", "course_templates"), "t")
        .join_as(
            CrossJoin,
            ("private", "exchange_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "staff")).or(membership(Expr::col(("t", "owner_organisation_id")))),
        )
        .take()
}
fn runs() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("t", "title"), ("r", "organisation_id")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "exchange_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "staff")).or(membership(Expr::col(("r", "organisation_id")))))
        .take()
}
fn jobs() -> SelectStatement {
    let staff = Expr::col(("a", "staff")).and(Expr::col(("a", "jobs")));
    Query::select()
        .columns([("j", "id"), ("j", "title"), ("o", "organisation_id")])
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("private", "reader_job_owners"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            CrossJoin,
            ("private", "exchange_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(staff.or(membership(Expr::col(("o", "organisation_id"))).and(visible_job())))
        .take()
}
fn labels() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("p", "display_name")])
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("j", "company_internal")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(staff_jobs())
        .and_where(grant("finance.manage"))
        .and_where(grant("finance.gross.read"))
        .and_where(visible_job())
        .take()
}
fn requests() -> SelectStatement {
    let client = Query::select()
        .expr(Expr::val(1))
        .from(("private", "exchange_scope"))
        .and_where(Expr::col("client"))
        .take();
    Query::select()
        .columns([("q", "id"), ("q", "organisation_id")])
        .expr_as(
            Expr::col(("q", "payload")).binary(PgBinOper::CastJsonField, "title"),
            "title",
        )
        .expr_as(
            Expr::col(("q", "payload")).binary(PgBinOper::GetJsonField, "sessions"),
            "sessions",
        )
        .from_as(("private", "client_course_requests"), "q")
        .and_where(Expr::col(("q", "status")).eq("submitted"))
        .and_where(Expr::col(("q", "job_id")).is_null())
        .and_where(membership(Expr::col(("q", "organisation_id"))))
        .and_where(Expr::exists(client))
        .take()
}
fn slots(table: &'static str, key: &'static str, scope: &'static str) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", key)), "id")
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", table), "s")
        .join_as(
            InnerJoin,
            ("private", scope),
            "visible",
            Expr::col(("visible", "id")).equals(("s", key)),
        )
        .take()
}

pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    access.guard(
        "import_writer",
        allowed("pricing_writer")
            .and(staff_jobs())
            .and(grant("finance.manage")),
    )?;
    write::install(access)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn teacher_selection_is_global_but_staff_only() {
        let sql = teachers().to_string(PostgresQueryBuilder);
        for term in [
            r#""p"."active""#,
            "'lecturer'",
            "'senior_lecturer'",
            "exchange_scope",
            "staff",
            "jobs",
        ] {
            assert!(sql.contains(term), "{sql}");
        }
        assert!(!sql.contains("organisation_id"));
        assert!(!sql.contains("company_lecturer"));
    }

    #[test]
    fn pending_requests_keep_structured_sessions_and_text_titles() {
        let sql = requests().to_string(PostgresQueryBuilder);
        for term in [
            "->> 'title'",
            "-> 'sessions'",
            "dashboard_memberships",
            "'submitted'",
            r#""job_id" IS NULL"#,
        ] {
            assert!(sql.contains(term), "{sql}");
        }
    }
}
