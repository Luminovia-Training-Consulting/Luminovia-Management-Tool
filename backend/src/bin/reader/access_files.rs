//! Every grant is bound to the exact signed-in request and selected revision.
//! Only the three legacy path-bearing contracts project storage keys.
use super::{Projection, commands::Commands};
mod documents {
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    fn course_document() -> Expr {
        Expr::col(("a", "route")).eq("/rpc/course_document_access")
    }

    fn identified_participant(user: (&'static str, &'static str)) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "profiles"), "p")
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
                    .and(Expr::col(("m", "organisation_id")).equals(("c", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("p", "id")).equals(user))
            .and_where(Expr::col(("p", "active")))
            .take()
    }

    pub(super) fn access_file_brand() -> SelectStatement {
        Query::select()
            .columns([("b", "name"), ("b", "short_name"), ("b", "theme_color")])
            .expr_as(Expr::col(("r", "name")), "release_name")
            .expr_as(Expr::col(("r", "short_name")), "release_short_name")
            .expr_as(Expr::col(("r", "theme_color")), "release_color")
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "academy_public_branding"),
                "b",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_pdf_release_brand"),
                "r",
                Expr::col(("r", "installation_id"))
                    .equals(("i", "installation_id"))
                    .and(
                        Expr::col(("r", "release_commit")).eq(Expr::col(("l", "terms"))
                            .binary(PgBinOper::CastJsonField, "release_commit")),
                    ),
            )
            .and_where(course_document())
            .and_where(Expr::col(("a", "kind")).is_in(["attendance", "completion"]))
            .and_where(
                Expr::col(("a", "internal"))
                    .not()
                    .and(Expr::col(("l", "installation_id")).is_not_null())
                    .or(Expr::col(("a", "internal")).and(Expr::col(("b", "name")).is_not_null())),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("b", "singleton")))
            .take()
    }

    pub(super) fn access_file_completion() -> SelectStatement {
        let enrolment = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "user_id")).equals(("r", "user_id")))
            .and_where(Expr::col(("e", "course_run_id")).equals(("c", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .and_where(Expr::exists(identified_participant(("e", "user_id"))))
            .take();
        let manager = Expr::col(("c", "manager"));
        let staff = Expr::col(("c", "teacher")).or(Expr::col(("c", "client")));
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "snapshot"),
                ("r", "created_at"),
                ("r", "academy_pdf_brand"),
            ])
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_completion_records"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("r", "revoked_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("r", "run_id"))
                    .and(Expr::col(("c", "premium")))
                    .and(
                        manager
                            .clone()
                            .or(staff.clone())
                            .or(Expr::col(("c", "learner"))),
                    ),
            )
            .and_where(course_document())
            .and_where(Expr::col(("a", "kind")).eq("completion"))
            .and_where(
                Expr::col(("r", "user_id"))
                    .equals(("a", "id"))
                    .or(manager)
                    .or(staff.and(Expr::exists(enrolment))),
            )
            .take()
    }

    pub(super) fn access_file_report() -> SelectStatement {
        let kind = || Expr::col(("a", "kind"));
        let internal = || Expr::col(("a", "internal"));
        Query::select()
            .columns([("c", "id"), ("c", "title")])
            .expr_as(Expr::col(("s", "id")), "session_id")
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "id")).equals(("a", "target")).and(
                    internal()
                        .and(kind().eq("attendance_session"))
                        .or(internal().not().and(kind().eq("attendance"))),
                ),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id")).eq(Func::coalesce([
                    Expr::col(("s", "course_run_id")),
                    Expr::col(("a", "target")),
                ])),
            )
            .and_where(course_document())
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client"))),
            )
            .and_where(
                Expr::col(("s", "id")).is_not_null().or(kind()
                    .eq("attendance")
                    .and(internal())
                    .and(Expr::col(("c", "premium")))),
            )
            .take()
    }

    pub(super) fn access_file_minutes() -> SelectStatement {
        Query::select()
            .columns([("t", "user_id"), ("t", "minutes")])
            .from_as(("private", "access_file_report"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "t",
                Expr::col(("t", "session_id")).equals(("r", "session_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "user_id"))
                    .equals(("t", "user_id"))
                    .and(Expr::col(("e", "course_run_id")).equals(("c", "id")))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::exists(identified_participant(("t", "user_id")))),
            )
            .take()
    }
}
#[path = "access_files/exam.rs"]
mod exam;
mod keys {
    //! Request identity pins and the legacy client request document gate.
    use crate::commands::{path, setting, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn access_file_keys() -> SelectStatement {
        let active_release = Expr::col(("i", "edition"))
            .eq("internal")
            .and(Expr::col(("i", "enabled")))
            .or(Expr::col(("i", "edition")).ne("internal").and(
                Expr::col(("i", "licensed_release"))
                    .equals(("i", "installed_release"))
                    .and(
                        Expr::col(("i", "starts_at"))
                            .lte(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
                    )
                    .and(
                        Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                            .lt(Expr::col(("i", "grace_until"))),
                    ),
            ));
        let client_request = Expr::col(("i", "edition"))
            .eq("internal")
            .and(Expr::col(("a", "operational")))
            .and(path().eq("/rpc/client_request_document_access"));
        let other_routes = path().is_in([
            "/rpc/course_document_access",
            "/rpc/course_chat_attachment_access",
            "/rpc/learning_portfolio_evidence_access",
            "/rpc/retained_course_file_access",
        ]);
        Query::select()
            .column(("a", "id"))
            .column(("a", "participant"))
            .column(("a", "operational"))
            .column(("i", "edition"))
            .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
            .expr_as(path(), "route")
            .expr_as(setting_uuid("luminovia.access_id"), "target")
            .expr_as(setting_uuid("luminovia.access_version"), "version_key")
            .expr_as(setting_uuid("luminovia.access_org"), "org")
            .expr_as(setting_uuid("luminovia.access_run"), "run_key")
            .expr_as(setting("luminovia.access_kind"), "kind")
            .expr_as(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.access_revision"))
                    .arg("")
                    .cast_as("integer"),
                "revision",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "reader_roles"))
                        .and_where(Expr::col("role").eq("admin"))
                        .take(),
                ),
                "admin",
            )
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
            .and_where(client_request.or(active_release.and(other_routes)))
            .take()
    }

    pub(super) fn access_file_request() -> SelectStatement {
        let verified_version = Query::select()
            .column(("v", "id"))
            .expr_as(Expr::col(("d", "id")), "document_id")
            .column(("v", "object_path"))
            .column(("v", "original_name"))
            .column(("v", "mime_type"))
            .column(("v", "sha256"))
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "kind")).eq("material"))
                    .and(Expr::col(("d", "scope")).eq("personal"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(crate::file_receipts::unfenced()),
            )
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .take();
        let finance = crate::reader_scope::grant("finance.gross.read");
        let dashboard = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                .take(),
        );
        let brief_for_version = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "client_request_briefs"), "b")
                .from_function(
                    Func::cust("pg_catalog.jsonb_array_elements").arg(
                        Expr::col(("b", "content")).binary(PgBinOper::GetJsonField, "documents"),
                    ),
                    "item",
                )
                .and_where(Expr::col(("b", "request_id")).equals(("r", "id")))
                .and_where(
                    Expr::col("item")
                        .binary(PgBinOper::CastJsonField, "version_id")
                        .eq(Expr::col(("a", "version_key")).cast_as("text")),
                )
                .take(),
        );
        Query::select()
            .columns([
                ("v", "id"),
                ("v", "document_id"),
                ("v", "object_path"),
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "sha256"),
            ])
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "client_course_requests"),
                "r",
                Expr::col(("r", "id")).equals(("a", "target")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_subquery(
                JoinType::LeftJoin,
                verified_version,
                "v",
                Expr::col(("v", "id")).equals(("a", "version_key")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/client_request_document_access"))
            .and_where(finance.or(dashboard))
            .and_where(brief_for_version)
            .take()
    }
}
mod material {
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn access_file_material() -> SelectStatement {
        let attendance = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                Expr::col(("e", "resource_id"))
                    .equals(("x", "id"))
                    .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
            )
            .take();
        let exams = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take();
        let deleting = crate::file_receipts::material_deletion([
            ("x", "id"),
            ("v", "id"),
            ("c", "id"),
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "uploaded_by"),
            ("c", "organisation_id"),
            ("x", "created_by"),
        ]);
        Query::select()
            .columns([("v", "id")])
            .expr_as(Expr::col(("d", "id")), "document_id")
            .columns([
                ("v", "original_name"),
                ("v", "object_path"),
                ("v", "sha256"),
                ("v", "mime_type"),
            ])
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_resources"),
                "x",
                Expr::col(("x", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("x", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id")).equals(("x", "run_id")).and(
                    Expr::col(("c", "manager"))
                        .or(Expr::col(("c", "teacher")))
                        .or(Expr::col(("c", "client")))
                        .or(Expr::col(("c", "learner"))),
                ),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("x", "version_id"))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::col(("d", "unfenced"))),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/course_document_access"))
            .and_where(Expr::col(("a", "kind")).eq("resource"))
            .and_where(
                Expr::col(("a", "internal"))
                    .or(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$")),
            )
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("x", "audience")).eq("all"))
                    .or(Expr::col(("c", "client")).and(Expr::col(("x", "audience")).eq("client")))
                    .or(Expr::col(("c", "learner"))
                        .and(Expr::col(("x", "audience")).eq("participants"))),
            )
            .and_where(
                Expr::col(("c", "premium")).or(Expr::col(("x", "category"))
                    .eq("material")
                    .and(Expr::col(("d", "kind")).eq("material"))
                    .and(Expr::not(Expr::exists(attendance)))
                    .and(Expr::not(Expr::exists(exams)))),
            )
            .and_where(deleting.not())
            .take()
    }
}
mod retained {
    //! Retained course files available only through the explicit admin inspection route.
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn access_file_retained_run() -> SelectStatement {
        let premium = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("p", "enabled")))
            .and_where(Expr::col(("p", "activation")))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "id")
            .expr_as(Expr::col(("o", "id")), "org")
            .from_as(("private", "access_file_keys"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("a", "run_key"))
                    .and(Expr::col(("r", "organisation_id")).equals(("a", "org"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("a", "org")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/retained_course_file_access"))
            .and_where(Expr::col(("a", "admin")))
            .and_where(Expr::col(("a", "internal")))
            .and_where(
                Expr::col(("o", "archived_at"))
                    .is_not_null()
                    .or(Expr::exists(premium).not()),
            )
            .take()
    }

    pub(super) fn access_file_retained() -> SelectStatement {
        let files = Query::select()
            .expr_as(Expr::val("material"), "kind")
            .expr(Expr::col("id"))
            .expr(Expr::col("run_id"))
            .expr(Expr::col("version_id"))
            .from(("private", "course_resources"))
            .and_where(Expr::col("category").eq("material"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .expr(Expr::val("exam"))
                    .expr(Expr::col("id"))
                    .expr(Expr::col("run_id"))
                    .expr(Expr::col("version_id"))
                    .from(("private", "course_exam_documents"))
                    .take(),
            )
            .take();
        Query::select()
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns([
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("v", "sha256"),
            ])
            .expr_as(Expr::col(("r", "id")), "run_id")
            .from_as(("private", "access_file_retained_run"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "access_file_keys"),
                "a",
                Expr::val(true),
            )
            .join_subquery(
                JoinType::InnerJoin,
                files,
                "f",
                Expr::col(("f", "id")).equals(("a", "target")).and(
                    Expr::col(("f", "kind"))
                        .equals(("a", "kind"))
                        .and(Expr::col(("f", "version_id")).equals(("a", "version_key"))),
                ),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("f", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::col(("f", "run_id")).equals(("r", "id")))
            .and_where(crate::file_receipts::unfenced())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
            .and_where(Expr::col(("v", "size_bytes")).between(1, 104857600))
            .and_where(
                Expr::col(("f", "kind"))
                    .ne("exam")
                    .or(Expr::col(("v", "mime_type")).eq("application/pdf")),
            )
            .take()
    }
}
mod verified {
    //! Only return the selected version after both the caller and file are verified.
    use crate::file_receipts::{accepted, chat_attachment, unfenced};
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

    fn request(route: &'static str) -> SelectStatement {
        Query::select()
            .from_as(("private", "access_file_keys"), "a")
            .and_where(Expr::col(("a", "route")).eq(route))
            .take()
    }

    fn current_document() -> Expr {
        Expr::col(("d", "id"))
            .equals(("v", "document_id"))
            .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
    }

    pub(super) fn portfolio() -> SelectStatement {
        let own = Expr::col(("a", "kind"))
            .eq("own")
            .and(Expr::col(("e", "id")).equals(("a", "target")))
            .and(Expr::col(("e", "owner_id")).equals(("a", "id")));
        let share = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_portfolio_shares"), "s")
            .join_as(
                InnerJoin,
                ("private", "paths_instructor"),
                "t",
                Expr::col(("t", "run")).equals(("s", "course_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "paths_learners"),
                "l",
                Expr::col(("l", "run"))
                    .equals(("s", "course_id"))
                    .and(Expr::col(("l", "learner")).equals(("e", "owner_id"))),
            )
            .and_where(Expr::col(("s", "id")).equals(("a", "target")))
            .and_where(Expr::col(("s", "entry_id")).equals(("e", "id")))
            .and_where(Expr::col(("s", "revision")).equals(("a", "revision")))
            .and_where(Expr::col(("s", "teacher_id")).equals(("a", "id")))
            .and_where(Expr::col(("s", "revoked_at")).is_null())
            .take();
        request("/rpc/learning_portfolio_evidence_access")
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns(["original_name", "mime_type", "size_bytes", "sha256"].map(|c| ("v", c)))
            .join_as(
                InnerJoin,
                ("private", "learning_portfolio_evidence"),
                "link",
                Expr::col(("link", "version_id"))
                    .equals(("a", "version_key"))
                    .and(Expr::col(("link", "revision")).equals(("a", "revision"))),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_portfolio_entries"),
                "e",
                Expr::col(("e", "id"))
                    .equals(("link", "entry_id"))
                    .and(Expr::col(("e", "deleted_at")).is_null())
                    .and(Expr::col(("e", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_portfolio_uploads"),
                "u",
                Expr::col(("u", "version_id")).equals(("link", "version_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("u", "version_id"))
                    .and(Expr::col(("v", "uploaded_by")).equals(("e", "owner_id")))
                    .and(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                current_document()
                    .and(Expr::col(("d", "owner_id")).equals(("e", "owner_id")))
                    .and(Expr::col(("d", "kind")).eq("portfolio_evidence"))
                    .and(Expr::col(("d", "status")).eq("clean"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(unfenced())
            .and_where(accepted(Expr::col(("a", "edition"))))
            .and_where(
                own.or(Expr::col(("a", "kind"))
                    .eq("shared")
                    .and(Expr::exists(share))),
            )
            .take()
    }

    fn chat_access() -> Expr {
        let internal = Expr::col(("a", "internal"));
        let admin = internal
            .clone()
            .and(Expr::col(("a", "admin")))
            .and(Expr::col(("a", "org")).equals(("r", "organisation_id")));
        let hidden = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "chat_hidden_messages"), "h")
            .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
            .and_where(Expr::col(("h", "user_id")).equals(("a", "id")))
            .take();
        let member = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "chat_members"), "cm")
            .and_where(Expr::col(("cm", "room_id")).equals(("room", "id")))
            .and_where(Expr::col(("cm", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("cm", "removed_at")).is_null())
            .take();
        let confirmed = Query::select()
            .expr(Expr::val(1))
            .from_as(("auth", "users"), "u")
            .and_where(Expr::col(("u", "id")).equals(("a", "id")))
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .take();
        let learner = Expr::col(("c", "learner")).and(
            internal
                .clone()
                .and(Expr::col(("a", "participant")))
                .or(internal.clone().not().and(Expr::exists(confirmed))),
        );
        let eligible = Expr::col(("c", "manager"))
            .or(Expr::col(("c", "teacher")))
            .or(learner);
        let context = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_context"), "c")
            .and_where(Expr::col(("c", "id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "premium")))
            .and_where(
                internal
                    .and(Expr::col(("c", "client")))
                    .or(Expr::exists(member).and(eligible)),
            )
            .take();
        admin.or(Expr::col(("a", "org"))
            .is_null()
            .and(Expr::exists(hidden).not())
            .and(Expr::exists(context)))
    }

    pub(super) fn chat() -> SelectStatement {
        request("/rpc/course_chat_attachment_access")
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns(
                [
                    "original_name",
                    "mime_type",
                    "size_bytes",
                    "sha256",
                    "object_path",
                ]
                .map(|c| ("v", c)),
            )
            .expr_as(Expr::col(("r", "id")), "run_id")
            .column(("r", "organisation_id"))
            .join_as(
                InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("m", "deleted_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "chat_rooms"),
                "room",
                Expr::col(("room", "id"))
                    .equals(("m", "room_id"))
                    .and(Expr::col(("room", "kind")).eq("participant_course")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("room", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("m", "document_id"))
                    .and(Expr::col(("d", "room_id")).equals(("m", "room_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "version_key"))
                    .and(current_document()),
            )
            .and_where(chat_access())
            .and_where(chat_attachment(
                Expr::col(("a", "internal")),
                Expr::col(("r", "id")),
                accepted(Expr::col(("a", "edition"))),
            ))
            .take()
    }

    pub(super) fn scan() -> SelectStatement {
        request("/rpc/course_document_access")
            .column(("v", "id"))
            .expr_as(Expr::col(("d", "id")), "document_id")
            .columns(["original_name", "object_path", "sha256", "mime_type"].map(|c| ("v", c)))
            .join_as(
                InnerJoin,
                ("private", "course_attendance_evidence"),
                "e",
                Expr::col(("e", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("e", "source")).eq("academy_scan")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "id")).equals(("e", "session_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "course_run_id"))
                    .and(Expr::col(("c", "premium"))),
            )
            .join_as(
                InnerJoin,
                ("private", "academy_course_material_intake"),
                "x",
                Expr::col(("x", "run_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("x", "session_id")).equals(("e", "session_id")))
                    .and(Expr::col(("x", "version_id")).equals(("e", "version_id")))
                    .and(Expr::col(("x", "purpose")).eq("attendance_evidence")),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("x", "version_id"))
                    .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
                    .and(Expr::col(("v", "status")).eq("clean"))
                    .and(Expr::col(("v", "version")).eq(1)),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                current_document()
                    .and(Expr::col(("d", "status")).eq("clean"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::col(("a", "kind")).eq("attendance_evidence"))
            .and_where(Expr::col(("a", "internal")).not())
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client"))),
            )
            .and_where(accepted(Expr::col(("a", "edition"))))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
            .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
            .and_where(unfenced())
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let retained = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "access_file_retained_run"))
                .take(),
        );
        c.install_built(
            "access_file_lock_",
            retained,
            &[
                (
                    "actor",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id",
                    "public.user_roles",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("role").eq("admin")),
                    "select,update(user_id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    member("id", "access_file_retained_run", "org"),
                    "select,update(id)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    member("id", "access_file_retained_run", "id"),
                    "select,update(id)",
                ),
            ],
        )?;
        let inspection = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "access_file_chat"), "f")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "access_file_keys"),
                    "a",
                    Expr::col(("a", "org")).equals(("f", "organisation_id")),
                )
                .and_where(Expr::col(("f", "run_id")).equals(("audit_events", "resource_id")))
                .and_where(Expr::col(("a", "admin")))
                .and_where(Expr::col(("a", "internal")))
                .take(),
        );
        let scoped = Expr::col("action")
            .eq("course.chat_inspected")
            .and(inspection)
            .or(Expr::col("action")
                .eq("course.retained_file_download_authorized")
                .and(member("resource_id", "access_file_retained", "run_id")));
        c.install_built(
            "access_file_",
            Expr::col("actor_id").eq(uid()),
            &[(
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                scoped,
                "insert",
            )],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("access_file_keys", keys::access_file_keys()),
    built_view!("access_file_request", keys::access_file_request()),
    built_view!("access_file_portfolio", verified::portfolio()),
    built_view!("access_file_chat", verified::chat()),
    built_view!(
        "access_file_retained_run",
        retained::access_file_retained_run()
    ),
    built_view!("access_file_retained", retained::access_file_retained()),
    built_view!("access_file_material", material::access_file_material()),
    // Include in the installer's optional website attachment exclusion list.
    built_view!(
        "access_file_exam_revisions",
        exam::access_file_exam_revisions()
    ),
    built_view!("access_file_exam_window", exam::access_file_exam_window()),
    built_view!("access_file_exam", exam::access_file_exam()),
    built_view!("access_file_scan", verified::scan()),
    built_view!("access_file_brand", documents::access_file_brand()),
    built_view!(
        "access_file_completion",
        documents::access_file_completion()
    ),
    built_view!("access_file_report", documents::access_file_report()),
    built_view!("access_file_minutes", documents::access_file_minutes()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
