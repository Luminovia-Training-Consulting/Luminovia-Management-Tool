use super::col;
use crate::reader_scope::teaching_role;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

fn related(table: &'static str, field: &'static str, target: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", table), "x")
            .and_where(col("x", field).eq(target))
            .take(),
    )
}

fn teaching() -> Expr {
    let assigned = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id").equals(("j", "id")),
        )
        .and_where(col("j", "course_run_id").equals(("r", "id")))
        .and_where(col("c", "lecturer_id").equals(("a", "id")))
        .and_where(col("c", "status").eq("confirmed"))
        .take();
    teaching_role()
        .and(
            related(
                "reader_company_blocks",
                "organisation_id",
                col("r", "organisation_id"),
            )
            .not(),
        )
        .and(Expr::exists(assigned))
}

fn enrolled() -> Expr {
    let valid = Query::select()
        .expr(1)
        .from_as(("public", "course_enrolments"), "e")
        .join_as(
            InnerJoin,
            ("public", "user_roles"),
            "u",
            col("u", "user_id")
                .equals(("e", "user_id"))
                .and(col("u", "role").eq("participant")),
        )
        .join_as(
            InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            col("m", "user_id")
                .equals(("e", "user_id"))
                .and(col("m", "organisation_id").equals(("r", "organisation_id")))
                .and(col("m", "status").eq("active")),
        )
        .and_where(col("e", "user_id").equals(("a", "id")))
        .and_where(col("e", "course_run_id").equals(("r", "id")))
        .and_where(col("e", "status").is_in(["enrolled", "completed"]))
        .take();
    Expr::exists(valid)
}

// Archived runs may establish organisation visibility but cannot be course results.
pub(super) fn runs() -> SelectStatement {
    let premium = related("profile_premium", "id", col("r", "organisation_id"));
    let participant = col("r", "archived_at")
        .is_null()
        .and(premium.clone())
        .and(enrolled());
    let client = related(
        "reader_lms_clients",
        "organisation_id",
        col("r", "organisation_id"),
    );
    Query::select()
        .columns(["id", "organisation_id", "template_id", "archived_at"].map(|k| ("r", k)))
        .expr_as(
            related("reader_customer_runs", "id", col("r", "id")),
            "disclosed",
        )
        .expr_as(premium, "premium")
        .from_as(("private", "search_actor"), "a")
        .from_as(("public", "course_runs"), "r")
        .and_where(
            col("a", "courses")
                .or(client)
                .or(teaching())
                .or(participant),
        )
        .take()
}
pub(super) fn courses() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "premium"),
            ("t", "title"),
            ("t", "description"),
        ])
        .expr_as(col("o", "name"), "customer")
        .from_as(("private", "search_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            col("t", "id").equals(("r", "template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            col("r", "disclosed").and(col("o", "id").equals(("r", "organisation_id"))),
        )
        .and_where(col("r", "archived_at").is_null())
        .take()
}
pub(super) fn clients() -> SelectStatement {
    let member = related("dashboard_memberships", "organisation_id", col("o", "id"));
    let disclosed = Query::select()
        .expr(1)
        .from_as(("private", "search_runs"), "r")
        .and_where(col("r", "organisation_id").equals(("o", "id")))
        .and_where(col("r", "disclosed"))
        .take();
    Query::select()
        .columns([("o", "id"), ("o", "name")])
        .expr_as(col("a", "companies"), "manager")
        .expr_as(member.clone(), "member")
        .from_as(("private", "search_actor"), "a")
        .from_as(("public", "organisations"), "o")
        .and_where(col("a", "operational"))
        .and_where(col("o", "archived_at").is_null())
        .and_where(col("a", "companies").or(member).or(Expr::exists(disclosed)))
        .take()
}
