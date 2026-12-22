//! Offline provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
#[path = "service_dao.rs"]
mod dao;
use crate::worker_login::validate_login;
use dao::{
    GRANT_DOCUMENT_STATUS, GRANT_INSERT, GRANT_LOCK_ID, GRANT_SELECT, GRANT_VERSION_SCAN,
    LOCAL_CHECK, ViewGrant, write_view,
};
use std::io::{self, Write};

mod audit {
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn statement() -> SelectStatement {
        let saved = Query::select()
            .expr(1)
            .from_as(("private", "billing_worker_authorized"), "w")
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("w", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("w", "version_id")))
                    .and(Expr::col(("d", "status")).eq("clean"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("w", "version_id"))
                    .and(Expr::col(("v", "status")).eq("clean"))
                    .and(Expr::col(("v", "sha256")).equals(("w", "digest")))
                    .and(Expr::col(("v", "scanner_version")).equals(("w", "scanner"))),
            )
            .and_where(Expr::col(("w", "document_id")).equals(("audit_events", "resource_id")))
            .and_where(Expr::col(("w", "actor")).equals(("audit_events", "actor_id")))
            .take();
        Query::select()
            .columns(["actor_id", "action", "resource_id"])
            .from(("public", "audit_events"))
            .and_where(
                Expr::col("action").is_in(["document.format_validated", "document.scan_clean"]),
            )
            .and_where(Expr::exists(saved))
            .take()
    }
}
mod authorized {
    use crate::reader_scope::lecturer;
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn statement() -> SelectStatement {
        let finance = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("w", "actor")))
            .and_where(Expr::col(("r", "permission")).eq("finance.manage"))
            .take();
        let target = Expr::col(("op", "target_id"));
        let deletion = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                Expr::col(("op", "kind"))
                    .eq("document")
                    .and(target.clone().equals(("w", "document_id")))
                    .or(Expr::col(("op", "kind"))
                        .eq("account")
                        .and(Expr::col(("op", "status")).ne("completed"))
                        .and(
                            target.is_in([Expr::col(("w", "owner_id")), Expr::col(("w", "actor"))]),
                        )),
            )
            .take();
        let storage = Query::select()
            .expr(1)
            .from_as(("public", "document_versions"), "v")
            .join_as(
                InnerJoin,
                ("private", "deletion_storage_fences"),
                "f",
                Expr::col(("f", "path")).equals(("v", "object_path")),
            )
            .and_where(Expr::col(("v", "document_id")).equals(("w", "document_id")))
            .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
            .take();
        Query::select()
            .column(("w", Asterisk))
            .from_as(("private", "billing_worker_scope"), "w")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("w", "actor"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("w", "owner_id"))
                    .and(Expr::col(("o", "active"))),
            )
            .and_where(
                Expr::col(("w", "kind"))
                    .eq("expense_receipt")
                    .or(lecturer(("o", "id")).and(
                        Expr::col(("w", "actor"))
                            .equals(("w", "owner_id"))
                            .or(Expr::exists(finance)),
                    )),
            )
            .and_where(Expr::exists(deletion).not())
            .and_where(Expr::exists(storage).not())
            .take()
    }
}
mod locks {
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn profile() -> SelectStatement {
        let scope = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "billing_worker_scope"), "w")
            .and_where(
                Expr::col(("profiles", "id"))
                    .is_in([Expr::col(("w", "owner_id")), Expr::col(("w", "actor"))]),
            )
            .take();
        Query::select()
            .column(("profiles", "id"))
            .from(("public", "profiles"))
            .and_where(Expr::exists(scope))
            .take()
    }

    pub(super) fn lease() -> SelectStatement {
        Query::select()
            .column(("deletion_upload_leases", "id"))
            .from(("private", "deletion_upload_leases"))
            .and_where(
                Expr::col(("deletion_upload_leases", "id")).in_subquery(
                    Query::select()
                        .column("lease_id")
                        .from(("private", "billing_worker_scope"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn document() -> SelectStatement {
        let authorized = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "billing_worker_authorized"), "w")
            .and_where(Expr::col(("w", "document_id")).equals(("documents", "id")))
            .and_where(Expr::col(("w", "owner_id")).equals(("documents", "owner_id")))
            .and_where(Expr::col(("w", "version_id")).equals(("documents", "current_version_id")))
            .take();
        Query::select()
            .columns([
                ("documents", "id"),
                ("documents", "owner_id"),
                ("documents", "current_version_id"),
                ("documents", "status"),
            ])
            .from(("public", "documents"))
            .and_where(Expr::col(("documents", "deleted_at")).is_null())
            .and_where(Expr::exists(authorized))
            .take()
    }
}
mod scope {
    use crate::commands::{setting, setting_uuid};
    use crate::worker_login::worker_session;
    use sea_query::JoinType::{CrossJoin, InnerJoin};
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) fn statement(login: &str) -> SelectStatement {
        let digest = setting("luminovia.billing_sha256");
        let nullable = |value: Expr| Func::cust("nullif").arg(value).arg("");
        let receipt = Query::select()
            .expr(1)
            .from_as(("private", "expense_receipt_reservations"), "r")
            .and_where(Expr::col(("r", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("r", "owner_id")).equals(("v", "uploaded_by")))
            .and_where(Expr::col(("r", "expected_sha256")).eq(digest.clone()))
            .take();
        let invoice = Expr::col(("d", "kind"))
            .eq("invoice")
            .and(Expr::col(("v", "mime_type")).eq("application/pdf"));
        let expense = Expr::col(("d", "kind"))
            .eq("expense_receipt")
            .and(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
            .and(Expr::exists(receipt));
        Query::select()
            .expr_as(Expr::col(("d", "id")), "document_id")
            .expr_as(Expr::col(("v", "id")), "version_id")
            .expr_as(Expr::col(("v", "uploaded_by")), "actor")
            .columns([("d", "owner_id"), ("d", "kind")])
            .expr_as(Expr::col(("l", "id")), "lease_id")
            .expr_as(nullable(digest), "digest")
            .expr_as(nullable(setting("luminovia.billing_scanner")), "scanner")
            .from_as(("private", "installation_identity"), "i")
            .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id")).equals(("d", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "deletion_upload_leases"),
                "l",
                Expr::col(("l", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("l", "version_id")).equals(("v", "id"))),
            )
            .and_where(worker_session(login))
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(
                Expr::col(("i", "installation_id"))
                    .eq(setting_uuid("luminovia.billing_installation")),
            )
            .and_where(Expr::col(("v", "uploaded_by")).eq(setting_uuid("luminovia.billing_actor")))
            .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.billing_document")))
            .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.billing_version")))
            .and_where(Expr::col(("l", "id")).eq(setting_uuid("luminovia.billing_lease")))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq(setting("luminovia.billing_kind")))
            .and_where(invoice.or(expense))
            .take()
    }
}
mod version {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn statement() -> SelectStatement {
        let authorized = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "billing_worker_authorized"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("w", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("w", "version_id")))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::col(("w", "document_id")).equals(("document_versions", "document_id")))
            .and_where(Expr::col(("w", "version_id")).equals(("document_versions", "id")))
            .and_where(
                Expr::col(("document_versions", "status"))
                    .eq("scanning")
                    .or(Expr::col(("document_versions", "status"))
                        .eq("clean")
                        .and(Expr::col(("document_versions", "sha256")).equals(("w", "digest")))
                        .and(Expr::col(("document_versions", "scanner_version")).is_not_null())),
            )
            .take();

        Query::select()
            .columns(["id", "document_id", "status", "sha256", "scanner_version"])
            .from(("public", "document_versions"))
            .and_where(Expr::exists(authorized))
            .take()
    }
}
pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid billing worker login"))?;
    let definitions = [
        ViewGrant {
            name: "scope",
            query: scope::statement(login),
            permissions: GRANT_SELECT,
            check: "",
        },
        ViewGrant {
            name: "authorized",
            query: authorized::statement(),
            permissions: GRANT_SELECT,
            check: "",
        },
        ViewGrant {
            name: "profile",
            query: locks::profile(),
            permissions: GRANT_LOCK_ID,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "lease",
            query: locks::lease(),
            permissions: GRANT_LOCK_ID,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "document",
            query: locks::document(),
            permissions: GRANT_DOCUMENT_STATUS,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "version",
            query: version::statement(),
            permissions: GRANT_VERSION_SCAN,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "audit",
            query: audit::statement(),
            permissions: GRANT_INSERT,
            check: LOCAL_CHECK,
        },
    ];
    for view in definitions {
        write_view(out, view)?;
    }
    Ok(())
}

#[test]
fn billing_worker_keeps_session_and_receipt_fences() {
    let mut buffer = Vec::new();
    service_views(&mut buffer, "billing_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert_eq!(sql.matches("with local check option").count(), 5);
    assert_eq!(sql.matches(" to service_role;").count(), 7);
    for expected in [
        "SESSION_USER",
        "CURRENT_USER",
        "'billing_fixture'",
        "luminovia.billing_lease",
        r#""r"."owner_id" = "v"."uploaded_by""#,
        r#""v"."scanner_version" = "w"."scanner""#,
        r#""f"."path" = "v"."object_path""#,
    ] {
        assert!(sql.contains(expected), "missing {expected}");
    }
    assert!(service_views(&mut Vec::new(), "service_role").is_err());
}
