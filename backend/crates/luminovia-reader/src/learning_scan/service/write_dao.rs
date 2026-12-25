//! Only expose rows tied to this worker's active document and installation.
//! Column grants stay explicit because row locks need narrowly scoped UPDATE.
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

pub(super) struct Access {
    pub name: &'static str,
    pub query: SelectStatement,
    pub grants: &'static str,
}

fn scoped(field: &'static str, key: &'static str) -> Expr {
    Expr::col(field).in_subquery(
        Query::select()
            .column(key)
            .from(("private", "learning_worker_scope"))
            .take(),
    )
}

fn organisation(field: &'static str, internal: bool) -> Expr {
    let mut runs = Query::select();
    runs.column(("r", "organisation_id"))
        .from_as(("private", "learning_worker_scope"), "w")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("w", "run_id")),
        );
    if internal {
        runs.and_where(Expr::col(("w", "edition")).eq("internal"));
    }
    Expr::col(field).in_subquery(runs)
}

fn actor_match(
    source: &'static str,
    table: &'static str,
    key: &'static str,
    field: &'static str,
) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", source), "w")
            .and_where(Expr::col(("w", "actor")).equals((table, "user_id")))
            .and_where(Expr::col(("w", key)).equals((table, field)))
            .take(),
    )
}

fn platform() -> Expr {
    Expr::col("singleton").and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "learning_worker_scope"))
            .and_where(Expr::col("edition").eq("internal"))
            .and_where(Expr::col("run_id").is_not_null())
            .take(),
    ))
}

fn initial_scan() -> Expr {
    Expr::col(("w", "lease"))
        .is_null()
        .and(Expr::col(("w", "outcome")).eq("scanning"))
}

fn lease() -> Expr {
    // Release of a held lease must remain possible after access expires.
    let verified = Query::select()
        .expr(1)
        .from_as(("private", "learning_worker_authorized"), "a")
        .and_where(Expr::col(("a", "digest")).equals(("a", "expected_sha256")))
        .take();
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_worker_scope"), "w")
            .and_where(
                Expr::col(("w", "document_id")).equals(("deletion_upload_leases", "document_id")),
            )
            .and_where(
                Expr::col(("w", "version_id")).equals(("deletion_upload_leases", "version_id")),
            )
            .and_where(
                Expr::col(("w", "lease"))
                    .equals(("deletion_upload_leases", "id"))
                    .or(initial_scan().and(Expr::exists(verified))),
            )
            .take(),
    )
}

fn document() -> Expr {
    let held = Query::select()
        .expr(1)
        .from(("private", "learning_worker_lease"))
        .take();
    let allowed = Query::select()
        .expr(1)
        .from_as(("private", "learning_worker_authorized"), "w")
        .and_where(Expr::col(("w", "document_id")).equals(("documents", "id")))
        .and_where(Expr::col(("w", "version_id")).equals(("documents", "current_version_id")))
        .and_where(
            Expr::col(("w", "outcome"))
                .eq("scan_error")
                .or(Expr::col(("w", "digest")).equals(("w", "expected_sha256"))),
        )
        .and_where(initial_scan().or(Expr::exists(held)))
        .take();
    Expr::col("deleted_at").is_null().and(Expr::exists(allowed))
}

fn version() -> Expr {
    let repeated = Expr::col(("document_versions", "status"))
        .equals(("w", "outcome"))
        .and(Expr::col(("document_versions", "sha256")).equals(("w", "digest")))
        .and(Expr::col(("document_versions", "scanner_version")).is_not_null());
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_worker_authorized"), "w")
            .join_as(
                InnerJoin,
                ("private", "learning_worker_document"),
                "d",
                Expr::col(("d", "id")).equals(("w", "document_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_worker_lease"),
                "l",
                Expr::col(("l", "id")).equals(("w", "lease")),
            )
            .and_where(Expr::col(("w", "version_id")).equals(("document_versions", "id")))
            .and_where(Expr::col(("w", "document_id")).equals(("document_versions", "document_id")))
            .and_where(
                Expr::col(("document_versions", "status"))
                    .is_in(["scanning", "quarantined", "scan_error"])
                    .or(repeated),
            )
            .take(),
    )
}

fn audit() -> Expr {
    let clean = Expr::col(("w", "outcome"))
        .eq("clean")
        .and(Expr::col("action").is_in(["document.format_validated", "document.scan_clean"]));
    let rejected = Expr::col(("w", "outcome"))
        .eq("rejected")
        .and(Expr::col("action").eq("document.scan_rejected"));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_worker_authorized"), "w")
            .join_as(
                InnerJoin,
                ("private", "learning_worker_document"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("w", "document_id"))
                    .and(Expr::col(("d", "status")).equals(("w", "outcome"))),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_worker_version"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("w", "version_id"))
                    .and(Expr::col(("v", "status")).equals(("w", "outcome")))
                    .and(Expr::col(("v", "sha256")).equals(("w", "digest")))
                    .and(Expr::col(("v", "scanner_version")).equals(("w", "scanner"))),
            )
            .and_where(Expr::col(("w", "document_id")).equals(("audit_events", "resource_id")))
            .and_where(Expr::col(("w", "actor")).equals(("audit_events", "actor_id")))
            .and_where(clean.or(rejected))
            .take(),
    )
}

fn access<const N: usize>(
    name: &'static str,
    fields: [&'static str; N],
    table: (&'static str, &'static str),
    restriction: Expr,
    grants: &'static str,
) -> Access {
    Access {
        name,
        query: Query::select()
            .columns(fields)
            .from(table)
            .and_where(restriction)
            .take(),
        grants,
    }
}

pub(super) fn definitions() -> impl IntoIterator<Item = Access> {
    [
        access(
            "installation",
            ["singleton"],
            ("private", "installation_identity"),
            scoped("installation_id", "installation_id"),
            "select,update(singleton)",
        ),
        access(
            "platform",
            ["singleton"],
            ("private", "platform_lms_settings"),
            platform(),
            "select,update(singleton)",
        ),
        access(
            "identity",
            ["id"],
            ("auth", "users"),
            scoped("id", "actor"),
            "select,update(id)",
        ),
        access(
            "profile",
            ["id"],
            ("public", "profiles"),
            scoped("id", "actor"),
            "select,update(id)",
        ),
        access(
            "roles",
            ["user_id", "role"],
            ("public", "user_roles"),
            scoped("user_id", "actor"),
            "select,update(user_id)",
        ),
        access(
            "course",
            ["id"],
            ("public", "course_runs"),
            scoped("id", "run_id"),
            "select,update(id)",
        ),
        access(
            "company",
            ["id"],
            ("public", "organisations"),
            organisation("id", false),
            "select,update(id)",
        ),
        access(
            "premium",
            ["organisation_id"],
            ("private", "company_premium_settings"),
            organisation("organisation_id", true),
            "select,update(organisation_id)",
        ),
        access(
            "client",
            ["user_id"],
            ("public", "client_organisation_memberships"),
            actor_match(
                "learning_worker_facts",
                "client_organisation_memberships",
                "organisation_id",
                "organisation_id",
            ),
            "select,update(user_id)",
        ),
        access(
            "participant",
            ["user_id"],
            ("private", "company_participant_memberships"),
            actor_match(
                "learning_worker_facts",
                "company_participant_memberships",
                "organisation_id",
                "organisation_id",
            ),
            "select,update(user_id)",
        ),
        access(
            "enrolment",
            ["user_id"],
            ("public", "course_enrolments"),
            actor_match(
                "learning_worker_scope",
                "course_enrolments",
                "run_id",
                "course_run_id",
            ),
            "select,update(user_id)",
        ),
        access(
            "room",
            ["id"],
            ("public", "chat_rooms"),
            scoped("id", "room_id"),
            "select,update(id)",
        ),
        access(
            "member",
            ["user_id"],
            ("public", "chat_members"),
            actor_match(
                "learning_worker_scope",
                "chat_members",
                "room_id",
                "room_id",
            ),
            "select,update(user_id)",
        ),
        access(
            "session",
            ["id"],
            ("public", "course_sessions"),
            scoped("id", "session_id"),
            "select,update(id)",
        ),
        access(
            "portfolio",
            ["version_id"],
            ("private", "learning_portfolio_uploads"),
            scoped("version_id", "version_id"),
            "select,update(version_id)",
        ),
        access(
            "h5p",
            ["version_id"],
            ("private", "course_h5p_packages"),
            scoped("version_id", "version_id"),
            "select,update(version_id)",
        ),
        access(
            "scorm",
            ["version_id"],
            ("private", "course_scorm_packages"),
            scoped("version_id", "version_id"),
            "select,update(version_id)",
        ),
        access(
            "submission",
            ["version_id"],
            ("private", "course_submissions"),
            scoped("version_id", "version_id"),
            "select,update(version_id)",
        ),
        access(
            "academy",
            ["version_id"],
            ("private", "academy_course_material_intake"),
            scoped("version_id", "version_id"),
            "select,update(version_id)",
        ),
        access(
            "lease",
            ["id", "document_id", "version_id", "created_at"],
            ("private", "deletion_upload_leases"),
            lease(),
            "select,update(id),insert(document_id,version_id),delete",
        ),
        access(
            "document",
            ["id", "status"],
            ("public", "documents"),
            document(),
            "select,update(status)",
        ),
        access(
            "version",
            ["id", "status", "sha256", "scanner_version"],
            ("public", "document_versions"),
            version(),
            "select,update(status,sha256,scanner_version)",
        ),
        access(
            "audit",
            ["actor_id", "action", "resource_id"],
            ("public", "audit_events"),
            audit(),
            "insert",
        ),
    ]
}

#[test]
fn revoked_worker_can_release_a_lease_but_cannot_update_results() {
    use sea_query::PostgresQueryBuilder;
    for access in definitions() {
        let sql = access.query.to_string(PostgresQueryBuilder);
        match access.name {
            "lease" => {
                assert!(access.grants.ends_with(",delete"));
                assert!(sql.contains(r#""w"."lease" = "deletion_upload_leases"."id""#));
                assert!(sql.contains(r#""a"."digest" = "a"."expected_sha256""#));
            }
            "document" | "version" | "audit" => {
                assert!(sql.contains("learning_worker_authorized"));
                assert!(!access.grants.contains("delete"));
            }
            _ => assert!(!access.grants.contains("delete")),
        }
    }
}
