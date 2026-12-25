use crate::{
    commands::{path, scalar_field, setting_uuid, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
}

fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from((schema, table))
            .and_where(predicate)
            .take(),
    )
}

pub(super) fn paths_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("p", "display_name"), ("i", "edition")])
        .expr_as(grant("courses.manage"), "staff")
        .expr_as(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(now().lt(Expr::col(("i", "expires_at")))),
            "writable",
        )
        .expr_as(setting_uuid("luminovia.path_program"), "program")
        .expr_as(setting_uuid("luminovia.path_org"), "org")
        .expr_as(setting_uuid("luminovia.path_person"), "person")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(Expr::col(("i", "licensed_release"))
                    .equals(("i", "installed_release"))
                    .and(Expr::col(("i", "starts_at")).lte(now()))
                    .and(now().lt(Expr::col(("i", "grace_until"))))),
        )
        .take()
}

pub(super) fn paths_orgs() -> SelectStatement {
    let lms_client = exists(
        "private",
        "reader_lms_clients",
        Expr::col("organisation_id").equals(("o", "id")),
    );
    let participant_membership = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_participant_memberships"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("m", "user_id")),
            )
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .and_where(Expr::col(("u", "role")).eq("participant"))
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .take(),
    );
    let premium_company = exists(
        "private",
        "company_premium_settings",
        Expr::col("organisation_id")
            .equals(("o", "id"))
            .and(Expr::col("enabled"))
            .and(Expr::col("activation")),
    );
    let license_module = Expr::col(("i", "licensed_release"))
        .equals(("i", "installed_release"))
        .and(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")));
    Query::select()
        .columns([("o", "id"), ("o", "name")])
        .expr_as(Expr::col(("a", "staff")).or(lms_client.clone()), "manager")
        .expr_as(
            Func::cust("COALESCE")
                .arg(
                    Expr::col(("i", "edition"))
                        .eq("internal")
                        .and(premium_company)
                        .or(Expr::col(("i", "edition"))
                            .ne("internal")
                            .and(license_module)),
                )
                .arg(false),
            "grades",
        )
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(
            Expr::col(("i", "edition"))
                .ne("internal")
                .or(Expr::col(("i", "enabled"))),
        )
        .and_where(
            Expr::col(("a", "staff"))
                .or(lms_client)
                .or(participant_membership),
        )
        .take()
}

pub(super) fn paths_programs() -> SelectStatement {
    let learner_membership = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_program_members"), "m")
            .and_where(Expr::col(("m", "program_id")).equals(("p", "id")))
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_participant_memberships"), "x")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "user_roles"),
                        "u",
                        Expr::col(("u", "user_id")).equals(("x", "user_id")),
                    )
                    .and_where(Expr::col(("x", "organisation_id")).equals(("o", "id")))
                    .and_where(Expr::col(("x", "status")).eq("active"))
                    .and_where(Expr::col(("x", "user_id")).equals(("a", "id")))
                    .and_where(Expr::col(("u", "role")).eq("participant"))
                    .take(),
            ))
            .take(),
    );
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "organisation_id"),
            ("p", "title"),
            ("p", "description"),
            ("p", "sequential"),
            ("p", "archived_at"),
            ("p", "version"),
            ("p", "path_rules"),
            ("o", "name"),
            ("o", "manager"),
            ("o", "grades"),
        ])
        .expr_as(learner_membership, "learner")
        .from_as(("private", "learning_programs"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_orgs"),
            "o",
            Expr::col(("o", "id")).equals(("p", "organisation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("o", "manager")).or(exists(
                "private",
                "learning_program_members",
                Expr::col("program_id")
                    .equals(("p", "id"))
                    .and(Expr::col("user_id").equals(("a", "id"))),
            )),
        )
        .take()
}

pub(super) fn paths_selected() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "organisation_id"),
            ("p", "title"),
            ("p", "description"),
            ("p", "sequential"),
            ("p", "archived_at"),
            ("p", "version"),
            ("p", "path_rules"),
            ("p", "name"),
            ("p", "manager"),
            ("p", "grades"),
            ("p", "learner"),
        ])
        .from_as(("private", "paths_programs"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_actor"),
            "a",
            Expr::col(("p", "id")).equals(("a", "program")),
        )
        .take()
}

pub(super) fn paths_classes() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "name")])
        .from_as(("private", "course_classes"), "c")
        .and_where(
            Expr::col(("c", "organisation_id")).in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from_as(("private", "paths_selected"), "s")
                    .and_where(Expr::col(("s", "manager")))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn paths_members() -> SelectStatement {
    let participant = exists(
        "public",
        "user_roles",
        Expr::col("user_id")
            .equals(("p", "id"))
            .and(Expr::col("role").eq("participant")),
    );
    let active = Func::cust("COALESCE")
        .arg(
            Expr::col(("p", "active"))
                .and(Expr::col(("x", "status")).eq("active"))
                .and(participant),
        )
        .arg(false);
    Query::select()
        .columns([("m", "user_id"), ("p", "display_name")])
        .column(("x", "class_id"))
        .columns([("x", "version"), ("x", "status")])
        .expr_as(active, "active")
        .from_as(("private", "learning_program_members"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_selected"),
            "s",
            Expr::col(("s", "id")).equals(("m", "program_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("m", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_participant_memberships"),
            "x",
            Expr::col(("x", "user_id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("x", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .and_where(Expr::col(("s", "manager")).or(Expr::col(("m", "user_id")).eq(uid())))
        .take()
}

pub(super) fn paths_candidates() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "display_name"),
            ("p", "luminovia_user_id"),
        ])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_selected"),
            "s",
            Expr::col(("s", "organisation_id")).equals(("m", "organisation_id")),
        )
        .and_where(Expr::col(("s", "manager")))
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("m", "status")).eq("active"))
        .and_where(scalar_field("paths_actor", "writable"))
        .and_where(exists(
            "public",
            "user_roles",
            Expr::col("user_id")
                .equals(("p", "id"))
                .and(Expr::col("role").eq("participant")),
        ))
        .and_where(Expr::not(exists(
            "private",
            "learning_program_members",
            Expr::col("program_id")
                .equals(("s", "id"))
                .and(Expr::col("user_id").equals(("p", "id"))),
        )))
        .take()
}

pub(super) fn paths_runs_v2() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("t", "title"), ("r", "organisation_id")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("r", "published")))
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(
            Expr::col(("r", "organisation_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from_as(("private", "paths_orgs"), "o")
                    .and_where(Expr::col(("o", "manager")))
                    .take(),
            ),
        )
        .and_where(scalar_field("paths_actor", "writable"))
        .take()
}

pub(super) fn paths_run_sessions() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", "course_run_id")), "run_id")
        .column(("s", "starts_at"))
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_runs_v2"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn paths_steps() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "position"),
            ("c", "title"),
            ("c", "course_id"),
            ("c", "curriculum_course_id"),
        ])
        .expr_as(Expr::col(("r", "id")), "run")
        .columns([("r", "published"), ("r", "archived_at")])
        .from_as(("private", "learning_program_courses"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_selected"),
            "s",
            Expr::col(("s", "id")).equals(("c", "program_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("c", "course_id"))
                .and(Expr::col(("r", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .take()
}

pub(super) fn paths_curricula() -> SelectStatement {
    Query::select()
        .columns([("r", "revision"), ("r", "curriculum")])
        .from_as(("private", "learning_program_curriculum_revisions"), "r")
        .and_where(
            Expr::col(("r", "program_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "paths_selected"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn paths_exceptions() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "position"),
            ("e", "user_id"),
            ("e", "revision"),
            ("e", "active"),
        ])
        .from_as(("private", "learning_program_path_exceptions"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_members"),
            "m",
            Expr::col(("m", "user_id")).equals(("e", "user_id")),
        )
        .and_where(Expr::col(("e", "program_id")).eq(scalar_field("paths_actor", "program")))
        .take()
}

pub(super) fn paths_enrolments() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "course_run_id"),
            ("e", "user_id"),
            ("e", "status"),
            ("e", "updated_at"),
        ])
        .from_as(("public", "course_enrolments"), "e")
        .and_where(
            Expr::col(("e", "course_run_id")).in_subquery(
                Query::select()
                    .column("run")
                    .from(("private", "paths_steps"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("e", "user_id")).in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", "paths_members"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn paths_receipts() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "run_id"),
            ("r", "user_id"),
            ("r", "created_at"),
            ("r", "revoked_at"),
        ])
        .from_as(("private", "course_completion_records"), "r")
        .and_where(
            Expr::col(("r", "run_id")).in_subquery(
                Query::select()
                    .column("run")
                    .from(("private", "paths_steps"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("r", "user_id")).in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", "paths_members"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn paths_grades() -> SelectStatement {
    Query::select()
        .columns([
            ("g", "run_id"),
            ("g", "user_id"),
            ("g", "revision"),
            ("g", "released_at"),
            ("r", "policy_version"),
        ])
        .expr_as(
            Func::cust("pg_catalog.jsonb_extract_path_text")
                .arg(Expr::col(("r", "snapshot")))
                .arg("percent"),
            "percent",
        )
        .expr_as(
            Func::cust("pg_catalog.jsonb_extract_path_text")
                .arg(Expr::col(("r", "snapshot")))
                .arg("passed"),
            "passed",
        )
        .from_as(("private", "course_weighted_releases"), "g")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_weighted_reviews"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("g", "run_id"))
                .and(Expr::col(("r", "user_id")).equals(("g", "user_id")))
                .and(Expr::col(("r", "revision")).equals(("g", "review_revision"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("g", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("g", "user_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_members"),
            "m",
            Expr::col(("m", "user_id")).equals(("g", "user_id")),
        )
        .and_where(scalar_field("paths_selected", "grades"))
        .and_where(
            Expr::col(("m", "user_id"))
                .eq(uid())
                .or(scalar_field("paths_actor", "staff")),
        )
        .and_where(Expr::col(("m", "active")))
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .and_where(
            Expr::col(("g", "run_id")).in_subquery(
                Query::select()
                    .column("run")
                    .from_as(("private", "paths_steps"), "s")
                    .and_where(Expr::col(("s", "published")))
                    .and_where(Expr::col(("s", "archived_at")).is_null())
                    .take(),
            ),
        )
        .take()
}

pub(super) fn paths_person() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .from_as(("private", "paths_selected"), "s")
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .eq(Expr::col(("a", "person")))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::col(("m", "organisation_id")).equals(("s", "organisation_id")))
        .and_where(
            Expr::col(("s", "manager"))
                .or(Expr::col(("s", "learner")).and(Expr::col(("p", "id")).eq(uid()))),
        )
        .take()
}

pub(super) fn paths_activation() -> SelectStatement {
    Query::select()
        .column(("s", "run"))
        .from_as(("private", "paths_steps"), "s")
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_selected"),
            "p",
            Expr::val(true),
        )
        .and_where(Expr::col(("s", "run")).eq(setting_uuid("luminovia.path_course")))
        .and_where(Expr::col(("s", "published")))
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(Expr::col(("p", "archived_at")).is_null())
        .and_where(exists("private", "paths_person", Expr::val(true)))
        .and_where(
            Expr::col(("p", "manager"))
                .and(Expr::col(("s", "position")).eq(1))
                .and(path().eq("/rpc/enrol_learning_program"))
                .or(Expr::col(("a", "id"))
                    .eq(Expr::col(("a", "person")))
                    .and(Expr::col(("p", "learner")))
                    .and(path().eq("/rpc/start_learning_program_course"))),
        )
        .take()
}

pub(super) fn paths_course_access() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "display_name"),
            ("a", "edition"),
            ("a", "staff"),
            ("a", "writable"),
            ("a", "program"),
            ("a", "org"),
            ("a", "person"),
        ])
        .expr_as(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(Func::cust("COALESCE")
                    .arg(
                        Expr::col(("i", "licensed_release"))
                            .equals(("i", "installed_release"))
                            .and(
                                Expr::col(("i", "modules"))
                                    .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")),
                            ),
                    )
                    .arg(false)),
            "premium",
        )
        .expr_as(setting_uuid("luminovia.path_course"), "course")
        .from_as(("private", "paths_actor"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn pathway_scope_keeps_membership_and_course_access_gates() {
        let actor = paths_actor().to_string(PostgresQueryBuilder);
        assert!(actor.contains("path_program"));
        assert!(actor.contains("grace_until"));

        let programmes = paths_programs().to_string(PostgresQueryBuilder);
        assert!(programmes.contains("company_participant_memberships"));
        assert!(programmes.contains("learning_program_members"));

        let grades = paths_grades().to_string(PostgresQueryBuilder);
        assert!(grades.contains("review_revision"));
        assert!(!grades.contains("course_completion_records"));

        let activation = paths_activation().to_string(PostgresQueryBuilder);
        assert!(activation.contains("path_course"));
        assert!(activation.contains("enrol_learning_program"));
    }
}

#[test]
fn classes_and_exceptions_remain_scoped_by_private_reader_views() {
    use sea_query::PostgresQueryBuilder;
    let classes = paths_classes().to_string(PostgresQueryBuilder);
    assert!(classes.contains(r#""private"."course_classes""#));
    assert!(classes.contains("paths_selected"));
    let exceptions = paths_exceptions().to_string(PostgresQueryBuilder);
    assert!(exceptions.contains("paths_actor"));
    assert!(!exceptions.contains("luminovia.path_program"));
}
