//! Typed authority and publication state views for job publication.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(schema: &'static str, table: &'static str, alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .and_where(predicate)
            .take(),
    )
}

pub(super) fn plan() -> SelectStatement {
    let active_permissions = exists(
        "portal_publication",
        "permissions",
        "permission",
        Expr::val(true),
    );
    let target_plan = exists(
        "portal_publication",
        "target",
        "t",
        Expr::col(("t", "family"))
            .eq("job")
            .and(Expr::col(("t", "target")).equals(("p", "job_id")))
            .and(
                Expr::col(("t", "stage"))
                    .eq("open")
                    .and(
                        Expr::col(("p", "state"))
                            .is_in(["scheduled", "blocked"])
                            .or(Expr::col(("p", "state"))
                                .is_in(["active", "released"])
                                .and(active_permissions)),
                    )
                    .or(Expr::col(("t", "stage"))
                        .eq("close")
                        .and(Expr::col(("p", "state")).is_in(["active", "released", "expired"]))),
            ),
    );
    Query::select()
        .columns([
            ("p", "reviewed_by"),
            ("p", "worker_request_id"),
            ("p", "job_version"),
            ("p", "audience"),
            ("p", "opens_at"),
            ("p", "selection_ends_at"),
            ("p", "state"),
        ])
        .from_as(("private", "job_publication_plans"), "p")
        .and_where(target_plan)
        .take()
}

pub(super) fn permitted() -> SelectStatement {
    let target_open = exists(
        "portal_publication",
        "target",
        "t",
        Expr::col(("t", "family"))
            .eq("job")
            .and(Expr::col(("t", "stage")).eq("open")),
    );
    let permissions = exists("portal_publication", "permissions", "p", Expr::val(true));
    let roles = exists(
        "portal_publication",
        "roles",
        "r",
        Expr::col(("r", "role")).is_in([
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
            "client",
        ]),
    );
    let password_setup = exists(
        "private",
        "account_password_setup",
        "pw",
        Expr::col(("pw", "user_id")).equals(("r", "id")),
    );
    let admin_roles = exists(
        "portal_publication",
        "roles",
        "admin_role",
        Expr::col(("admin_role", "role")).is_in(["owner", "admin"]),
    );
    let verified_totp = exists(
        "auth",
        "mfa_factors",
        "f",
        Expr::col(("f", "user_id"))
            .equals(("r", "id"))
            .and(Expr::col(("f", "factor_type")).eq("totp"))
            .and(Expr::col(("f", "status")).eq("verified")),
    );
    let policy = Expr::col(("policy", "mode"))
        .eq("disabled")
        .or(admin_roles.not())
        .or(Expr::col(("policy", "mode"))
            .eq("enrolment")
            .and(verified_totp.not()));
    Query::select()
        .column(("r", "id"))
        .from_as(("portal_publication", "reviewer"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "privileged_authenticator_policy"),
            "policy",
            Expr::col(("policy", "singleton")),
        )
        .and_where(target_open)
        .and_where(permissions)
        .and_where(roles)
        .and_where(password_setup.not())
        .and_where(policy)
        .take()
}

pub(super) fn publish() -> SelectStatement {
    let eligible = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("portal_publication", "target"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("private", "job_publication_plans"),
                "p",
                Expr::col(("p", "job_id")).equals(("t", "target")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("portal_publication", "permitted"),
                "a",
                Expr::col(("a", "id")).equals(("t", "actor")),
            )
            .and_where(Expr::col(("t", "target")).equals(("j", "id")))
            .and_where(Expr::col(("t", "family")).eq("job"))
            .and_where(Expr::col(("t", "stage")).eq("open"))
            .and_where(Expr::col(("p", "state")).is_in(["active", "released"]))
            .and_where(Expr::col(("j", "status")).is_in(["draft", "published", "filled"]))
            .and_where(
                Expr::col(("j", "lifecycle_version"))
                    .cast_as("bigint")
                    .is_in([
                        Expr::col(("p", "job_version")),
                        Expr::col(("p", "job_version")).cast_as("bigint").add(1),
                    ]),
            )
            .take(),
    );
    Query::select()
        .columns([("j", "status"), ("j", "lifecycle_version")])
        .from_as(("public", "jobs"), "j")
        .and_where(eligible)
        .take()
}

pub(super) fn receipts() -> SelectStatement {
    let visible = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("portal_publication", "target"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("portal_publication", "permitted"),
                "a",
                Expr::col(("a", "id")).equals(("t", "actor")),
            )
            .and_where(Expr::col(("t", "family")).eq("job"))
            .and_where(Expr::col(("t", "stage")).eq("open"))
            .and_where(Expr::col(("r", "actor_id")).equals(("t", "actor")))
            .and_where(Expr::col(("r", "request_id")).equals(("t", "request_id")))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "actor_id"),
            ("r", "request_id"),
            ("r", "payload"),
            ("r", "result"),
        ])
        .from_as(("private", "job_lifecycle_requests"), "r")
        .and_where(visible)
        .take()
}

pub(super) fn job() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "created_by"),
            ("j", "company_internal"),
            ("j", "capacity"),
            ("j", "requires_contract"),
            ("j", "status"),
            ("j", "lifecycle_version"),
            ("j", "time_zone"),
            ("j", "rate_unit"),
            ("j", "delivery_type"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("j", "claim_deadline"),
            ("j", "description"),
            ("r", "organisation_id"),
            ("r", "creation_origin"),
            ("r", "own_lecturers_only"),
            ("r", "teaching_language"),
            ("r", "archived_at"),
            ("r", "template_id"),
            ("t", "stage"),
            ("t", "actor"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("portal_publication", "target"),
            "t",
            Expr::col(("t", "family"))
                .eq("job")
                .and(Expr::col(("t", "target")).equals(("j", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(
            Expr::col(("t", "stage"))
                .eq("open")
                .and(exists(
                    "portal_publication",
                    "permissions",
                    "p",
                    Expr::val(true),
                ))
                .or(Expr::col(("t", "stage"))
                    .eq("close")
                    .and(Expr::col(("j", "status")).eq("published"))
                    .and(exists(
                        "private",
                        "job_publication_plans",
                        "p",
                        Expr::col(("p", "job_id"))
                            .equals(("j", "id"))
                            .and(Expr::col(("p", "audience")).eq("priority"))
                            .and(Expr::col(("p", "state")).eq("released"))
                            .and(
                                Expr::col(("p", "selection_ends_at"))
                                    .lte(sea_query::Func::cust("pg_catalog.clock_timestamp")),
                            ),
                    ))),
        )
        .take()
}

#[test]
fn authority_views_keep_expected_relations_and_scopes() {
    use sea_query::PostgresQueryBuilder;
    let plan = plan().to_string(PostgresQueryBuilder);
    assert!(plan.contains("job_publication_plans") && plan.contains("permissions"));
    let permitted = permitted().to_string(PostgresQueryBuilder);
    assert!(
        permitted.contains("privileged_authenticator_policy") && permitted.contains("mfa_factors")
    );
    let publish = publish().to_string(PostgresQueryBuilder);
    assert!(publish.contains("job_version") && publish.contains("permitted"));
    let receipts = receipts().to_string(PostgresQueryBuilder);
    assert!(receipts.contains("request_id") && receipts.contains("permitted"));
    let job = job().to_string(PostgresQueryBuilder);
    assert!(job.contains("own_lecturers_only") && job.contains("selection_ends_at"));
}
