//! Pin the dedicated worker session to an installation and upload before
//! looking up the actor or deriving a lease scope.
use crate::commands::{setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};

fn upload(login: &str) -> SelectStatement {
    Query::select()
        .from_as(("private", "installation_identity"), "i")
        .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("d", "id")),
        )
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq("service_role"))
        .and_where(setting("role").eq("service_role"))
        .and_where(Expr::col(("i", "singleton")))
        .take()
}

/// The verified files service supplies no user ID.
pub(super) fn uploader(login: &str) -> SelectStatement {
    upload(login)
        .expr_as(Expr::col(("v", "uploaded_by")), "actor")
        .and_where(
            Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.scan_installation")),
        )
        .and_where(Expr::col(("v", "document_id")).eq(setting_uuid("luminovia.scan_doc")))
        .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.scan_version")))
        .and_where(Expr::col(("d", "kind")).is_in([
            "material",
            "chat",
            "participant_submission",
            "portfolio_evidence",
            "h5p_package",
            "scorm_package",
            "invoice",
            "expense_receipt",
        ]))
        .take()
}

fn allowed_source() -> Expr {
    let source = setting("luminovia.scan_scope");
    let academy = Expr::col(("a", "version_id"));
    let submission = Expr::col(("t", "version_id"));
    let personal = Expr::col(("d", "scope")).eq("personal");
    let kind = Expr::col(("d", "kind"));
    let chat = Expr::col(("d", "scope"))
        .eq("room")
        .and(kind.clone().eq("chat"))
        .and(Expr::col(("d", "message_only")))
        .and(Expr::col(("d", "room_id")).equals(("a", "room_id")));
    let purpose: Expr = Expr::case(Expr::col(("a", "purpose")).eq("course_chat"), chat)
        .finally(personal.clone().and(kind.clone().eq("material")))
        .into();
    let package = Expr::col(("p", "version_id"))
        .is_not_null()
        .or(Expr::col(("h", "version_id")).is_not_null())
        .or(Expr::col(("s", "version_id")).is_not_null());
    Expr::case(
        source.clone().eq("academy"),
        academy
            .clone()
            .is_not_null()
            .and(submission.clone().is_null())
            .and(purpose),
    )
    .case(
        source.clone().eq("submission"),
        kind.eq("participant_submission")
            .and(submission.clone().is_not_null())
            .and(academy.clone().is_null())
            .and(personal.clone()),
    )
    .case(
        source.eq("learning"),
        personal
            .and(academy.is_null())
            .and(submission.is_null())
            .and(package),
    )
    .finally(false)
    .into()
}

// Keep lease release possible after membership revocation or expiry.
pub(super) fn scope(login: &str) -> SelectStatement {
    let mut query = upload(login);
    query
        .expr_as(Expr::col(("d", "id")), "document_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "uploaded_by")), "actor")
        .columns([("d", "kind"), ("i", "installation_id"), ("i", "edition")])
        .expr_as(
            Func::coalesce(["a", "h", "s", "t"].map(|alias| Expr::col((alias, "run_id")))),
            "run_id",
        )
        .columns([
            ("a", "room_id"),
            ("a", "session_id"),
            ("a", "purpose"),
            ("a", "release_commit"),
            ("t", "assignment_id"),
            ("t", "is_exam"),
        ])
        .expr_as(
            Func::coalesce(
                ["a", "p", "h", "s", "t"].map(|alias| Expr::col((alias, "expected_sha256"))),
            ),
            "expected_sha256",
        )
        .expr_as(setting_uuid("luminovia.scan_lease"), "lease")
        .expr_as(setting("luminovia.scan_state"), "outcome")
        .expr_as(
            Func::cust("NULLIF")
                .arg(setting("luminovia.scan_hash"))
                .arg(""),
            "digest",
        )
        .expr_as(
            Func::cust("NULLIF")
                .arg(setting("luminovia.scan_scanner"))
                .arg(""),
            "scanner",
        );
    for (table, alias, kind) in [
        ("academy_course_material_intake", "a", None),
        (
            "learning_portfolio_uploads",
            "p",
            Some("portfolio_evidence"),
        ),
        ("course_h5p_packages", "h", Some("h5p_package")),
        ("course_scorm_packages", "s", Some("scorm_package")),
        ("course_submissions", "t", None),
    ] {
        let mut matched = Expr::col((alias, "version_id")).equals(("v", "id"));
        if let Some(kind) = kind {
            matched = matched.and(Expr::col(("d", "kind")).eq(kind));
        }
        query.join_as(LeftJoin, ("private", table), alias, matched);
    }
    for (field, key) in [
        (("i", "installation_id"), "luminovia.scan_installation"),
        (("v", "uploaded_by"), "luminovia.scan_actor"),
        (("d", "id"), "luminovia.scan_doc"),
        (("v", "id"), "luminovia.scan_version"),
    ] {
        query.and_where(Expr::col(field).cast_as("text").eq(setting(key)));
    }
    query
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("v", "version")).eq(1))
        .and_where(allowed_source())
        .take()
}

#[test]
fn discovery_and_lease_scope_require_the_same_worker_and_upload() {
    for query in [uploader("scan_login"), scope("scan_login")] {
        let sql = query.to_string(sea_query::PostgresQueryBuilder);
        for guard in [
            "SESSION_USER",
            "'scan_login'",
            "CURRENT_USER",
            "'service_role'",
            "'role'",
            "luminovia.scan_installation",
            "luminovia.scan_doc",
            "luminovia.scan_version",
        ] {
            assert!(sql.contains(guard), "missing worker constraint {guard}");
        }
    }
}
