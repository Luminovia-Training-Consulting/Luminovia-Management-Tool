use super::{column, existence_query};
use sea_query::JoinType::{InnerJoin, LeftJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Asterisk, Expr, ExprTrait, Func, Query, SelectStatement};

fn user_roles() -> SelectStatement {
    existence_query("public", "user_roles", "u")
        .and_where(column("u", "user_id").equals(("w", "actor")))
        .take()
}
fn roles(q: &mut SelectStatement) {
    let manager = user_roles()
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "p",
            column("p", "role").equals(("u", "role")),
        )
        .and_where(column("p", "permission").eq("courses.manage"))
        .and_where(column("u", "role").is_in([
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
            "client",
        ]))
        .take();
    let client = user_roles()
        .join_as(
            InnerJoin,
            ("public", "client_organisation_memberships"),
            "c",
            column("c", "user_id").equals(("u", "user_id")),
        )
        .and_where(column("u", "role").eq("client"))
        .and_where(column("c", "organisation_id").equals(("r", "organisation_id")))
        .and_where(column("c", "removed_at").is_null())
        .take();
    let mixed = user_roles()
        .and_where(column("u", "role").is_in(["management", "lecturer", "senior_lecturer"]))
        .take();
    let lecturer = user_roles()
        .and_where(column("u", "role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    let blocked = existence_query("private", "company_lecturer_blocks", "b")
        .and_where(column("b", "lecturer_id").equals(("w", "actor")))
        .and_where(column("b", "organisation_id").equals(("r", "organisation_id")))
        .and_where(column("b", "blocked"))
        .take();
    let instructor = existence_query("private", "academy_course_instructors", "x")
        .and_where(column("x", "claim_id").equals(("c", "id")))
        .and_where(column("x", "course_id").equals(("w", "run_id")))
        .and_where(column("x", "instructor_id").equals(("w", "actor")))
        .and_where(column("x", "released_at").is_null())
        .take();
    let claim = existence_query("public", "job_claims", "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            column("j", "id").equals(("c", "job_id")),
        )
        .and_where(column("c", "lecturer_id").equals(("w", "actor")))
        .and_where(column("j", "course_run_id").equals(("w", "run_id")))
        .and_where(column("c", "status").eq("confirmed"))
        .and_where(
            column("w", "edition")
                .eq("internal")
                .or(Expr::exists(instructor)),
        )
        .take();
    let learner = user_roles()
        .join_as(
            InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            column("m", "user_id").equals(("u", "user_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            column("e", "user_id")
                .equals(("u", "user_id"))
                .and(column("e", "course_run_id").equals(("w", "run_id"))),
        )
        .and_where(column("u", "role").eq("participant"))
        .and_where(column("m", "organisation_id").equals(("r", "organisation_id")))
        .and_where(column("m", "status").eq("active"))
        .and_where(column("e", "status").is_in(["enrolled", "completed"]))
        .and_where(
            column("w", "kind")
                .eq("chat")
                .or(column("e", "status").eq("enrolled")),
        )
        .take();
    q.expr_as(Expr::exists(manager), "manager")
        .expr_as(Expr::exists(client), "client")
        .expr_as(Expr::exists(mixed), "mixed")
        .expr_as(
            Expr::exists(lecturer)
                .and(Expr::exists(blocked).not())
                .and(Expr::exists(claim)),
            "teacher",
        )
        .expr_as(Expr::exists(learner), "learner");
}
pub(super) fn statement() -> SelectStatement {
    let company = existence_query("private", "company_premium_settings", "p")
        .and_where(column("p", "organisation_id").equals(("r", "organisation_id")))
        .and_where(column("p", "enabled"))
        .and_where(column("p", "activation"))
        .take();
    let modules = column("l", "terms")
        .binary(PgBinOper::GetJsonField, "modules")
        .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let premium = Expr::case(column("w", "edition").eq("internal"), Expr::exists(company))
        .finally(Func::coalesce([modules, Expr::val(false)]));
    let setup = existence_query("private", "account_password_setup", "pw")
        .and_where(column("pw", "user_id").equals(("w", "actor")))
        .take();
    let platform = existence_query("private", "platform_lms_settings", "s")
        .and_where(column("s", "singleton"))
        .and_where(column("s", "enabled"))
        .take();
    let portfolio = column("w", "kind").eq("portfolio_evidence");
    let legacy = column("w", "purpose")
        .is_null()
        .and(portfolio.clone().or(Expr::exists(platform)));
    let now = || Func::cust("statement_timestamp");
    let academy = column("l", "starts_at")
        .lte(now())
        .and(column("l", "expires_at").gt(now()))
        .and(
            column("l", "terms")
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(column("a", "release_commit")),
        )
        .and(
            column("w", "purpose")
                .is_null()
                .or(column("w", "release_commit").equals(("a", "release_commit"))),
        );
    let operations = existence_query("private", "deletion_operations", "op")
        .and_where(
            column("op", "kind")
                .eq("document")
                .and(column("op", "target_id").equals(("w", "document_id")))
                .or(column("op", "status").ne("completed").and(
                    column("op", "kind")
                        .eq("account")
                        .and(column("op", "target_id").equals(("w", "actor")))
                        .or(column("op", "kind")
                            .eq("chat_room")
                            .and(column("op", "target_id").equals(("w", "room_id")))),
                )),
        )
        .take();
    let fences = existence_query("public", "document_versions", "v")
        .join_as(
            InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            column("f", "path").equals(("v", "object_path")),
        )
        .and_where(column("v", "document_id").equals(("w", "document_id")))
        .and_where(column("f", "bucket").is_in(["portal-clean", "portal-quarantine"]))
        .take();
    let mut q = Query::select();
    q.column(("w", Asterisk)).column(("r", "organisation_id"));
    roles(&mut q);
    q.expr_as(
        column("user_account", "email_confirmed_at").is_not_null(),
        "verified",
    )
    .expr_as(premium, "premium")
    .from_as(("private", "learning_worker_scope"), "w")
    .join_as(
        InnerJoin,
        ("public", "profiles"),
        "p",
        column("p", "id")
            .equals(("w", "actor"))
            .and(column("p", "active")),
    )
    .join_as(
        InnerJoin,
        ("auth", "users"),
        "user_account",
        column("user_account", "id").equals(("w", "actor")),
    )
    .join_as(
        LeftJoin,
        ("public", "course_runs"),
        "r",
        column("r", "id").equals(("w", "run_id")),
    )
    .join_as(
        LeftJoin,
        ("public", "organisations"),
        "o",
        column("o", "id").equals(("r", "organisation_id")),
    )
    .join_as(
        LeftJoin,
        ("private", "installation_verified_licence"),
        "l",
        column("l", "installation_id").equals(("w", "installation_id")),
    )
    .join_as(
        LeftJoin,
        ("private", "academy_course_access"),
        "a",
        column("a", "installation_id").equals(("w", "installation_id")),
    )
    .and_where(column("w", "expected_sha256").is_not_null())
    .and_where(Expr::exists(setup).not())
    .and_where(
        portfolio.or(column("o", "id")
            .is_not_null()
            .and(column("r", "archived_at").is_null())
            .and(column("o", "archived_at").is_null())),
    )
    .and_where(Into::<Expr>::into(
        Expr::case(column("w", "edition").eq("internal"), legacy).finally(academy),
    ))
    .and_where(Expr::exists(operations).not())
    .and_where(Expr::exists(fences).not())
    .take()
}
