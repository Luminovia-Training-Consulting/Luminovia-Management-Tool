//! Limited document evidence for the framework agreement workflow. The
//! separate file gateway continues to authorize all access to PDF bytes.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

mod accounts {
    use crate::{
        commands::scalar_field,
        reader_scope::{grant, operational},
    };
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn contract_staff() -> SelectStatement {
        let staff = Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["admin", "management"]))
            .take();
        Query::select()
            .expr_as(
                grant("contracts.manage")
                    .and(Expr::exists(staff))
                    .and(operational()),
                "allowed",
            )
            .take()
    }

    pub(super) fn contract_accounts() -> SelectStatement {
        let eligible = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "lecturer",
                "senior_lecturer",
                "admin",
                "owner",
            ]))
            .take();
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(scalar_field("contract_staff", "allowed"))
            .and_where(Expr::exists(eligible))
            .take()
    }
}
mod company {
    //! Typed framework evidence visibility by company.
    use crate::reader_scope::{grant, operational};
    use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn roles(roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(roles.iter().copied()))
                .take(),
        )
    }

    pub(super) fn framework_permissions() -> SelectStatement {
        Query::select()
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(roles(&["client"]), "client")
            .expr_as(roles(&["admin", "management"]), "staff")
            .expr_as(
                grant("organisations.manage").and(grant("contracts.manage")),
                "manage",
            )
            .from_as(("private", "installation_identity"), "i")
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(operational())
            .take()
    }

    pub(super) fn framework_companies() -> SelectStatement {
        let listed =
            Expr::col(("p", "gross")).or(Expr::col(("m", "organisation_id")).is_not_null());
        let staff_dossier = Expr::col(("p", "client"))
            .not()
            .and(Expr::col(("p", "manage")));
        let dossier = Expr::col(("p", "client"))
            .and(Expr::col(("m", "organisation_id")).is_not_null())
            .or(staff_dossier.clone());
        Query::select()
            .columns([("o", "id"), ("o", "time_zone"), ("o", "name")])
            .expr_as(
                Expr::col(("p", "staff")).and(Expr::col(("p", "manage"))),
                "reviewer",
            )
            .expr_as(listed.clone(), "listed")
            .column(("p", "client"))
            .expr_as(dossier, "dossier")
            .from_as(("public", "organisations"), "o")
            .join_as(
                JoinType::CrossJoin,
                ("private", "framework_permissions"),
                "p",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("o", "id")),
            )
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(listed.or(staff_dossier))
            .take()
    }

    pub(super) fn framework_status() -> SelectStatement {
        Query::select()
            .columns([
                ("f", "organisation_id"),
                ("f", "shared_with_company"),
                ("f", "scanner_version"),
                ("f", "approved"),
                ("f", "valid_until"),
            ])
            .from_as(("private", "framework_evidence"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "framework_companies"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("f", "organisation_id"))
                    .and(Expr::col(("c", "listed"))),
            )
            .take()
    }

    pub(super) fn framework_files() -> SelectStatement {
        Query::select()
            .column(("f", Asterisk))
            .from_as(("private", "framework_evidence"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "framework_companies"),
                "c",
                Expr::col(("f", "organisation_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("c", "dossier")))
            .and_where(
                Expr::col(("c", "client"))
                    .eq(false)
                    .or(Expr::col(("f", "shared_with_company"))),
            )
            .take()
    }

    #[test]
    fn framework_company_views_keep_reviewer_and_dossier_visibility_separate() {
        use sea_query::PostgresQueryBuilder;
        let permissions = framework_permissions().to_string(PostgresQueryBuilder);
        let companies = framework_companies().to_string(PostgresQueryBuilder);
        let status = framework_status().to_string(PostgresQueryBuilder);
        let files = framework_files().to_string(PostgresQueryBuilder);
        assert!(permissions.contains("finance.gross.read"));
        assert!(
            permissions.contains("organisations.manage")
                && permissions.contains("contracts.manage")
        );
        assert!(
            permissions.contains("installation_identity") && permissions.contains("operational")
        );
        for field in ["reviewer", "listed", "dossier", "dashboard_memberships"] {
            assert!(
                companies.contains(field),
                "missing company access field {field}"
            );
        }
        assert!(status.contains("scanner_version") && status.contains("listed"));
        assert!(files.contains("\"f\".*") && files.contains("shared_with_company"));
    }
}
mod documents {
    //! Retained contract evidence and unregistered personal contract candidates.
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    pub(super) fn framework_evidence() -> SelectStatement {
        Query::select()
            .column(("f", "organisation_id"))
            .columns([("d", "id"), ("d", "created_at"), ("d", "original_name")])
            .column(("f", "shared_with_company"))
            .column(("v", "scanner_version"))
            .columns([("r", "approved"), ("r", "valid_until")])
            .from_as(("private", "organisation_contract_files"), "f")
            .join_as(
                InnerJoin,
                ("private", "framework_companies"),
                "c",
                Expr::col(("c", "id")).equals(("f", "organisation_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("f", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("f", "version_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("f", "version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "organisation_contract_reviews"),
                "r",
                Expr::col(("r", "document_id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("f", "retained_at")).is_not_null())
            .and_where(Expr::col(("d", "kind")).eq("organisation_contract"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("v", "version")).eq(1))
            .and_where(Expr::col(("v", "sha256")).equals(("f", "expected_sha256")))
            .and_where(super::document_guard(Some(Expr::col((
                "f",
                "organisation_id",
            )))))
            .take()
    }

    pub(super) fn contract_candidates() -> SelectStatement {
        Query::select()
            .column(("d", "owner_id"))
            .expr_as(Expr::col(("d", "id")), "document_id")
            .column(("d", "created_at"))
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns([("v", "original_name"), ("v", "sha256")])
            .from_as(("public", "documents"), "d")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
            )
            .and_where(crate::commands::scalar_field("contract_staff", "allowed"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("contract"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("public", "contracts"), "registered")
                        .and_where(
                            Expr::col(("registered", "document_version_id")).equals(("v", "id")),
                        )
                        .take(),
                )
                .not(),
            )
            .and_where(super::document_guard(None))
            .take()
    }

    #[test]
    fn framework_document_views_keep_receipt_scope_and_current_version_checks() {
        use sea_query::PostgresQueryBuilder;
        let evidence = framework_evidence().to_string(PostgresQueryBuilder);
        let candidates = contract_candidates().to_string(PostgresQueryBuilder);
        assert!(evidence.contains("organisation_contract"));
        assert!(evidence.contains("expected_sha256"));
        assert!(evidence.contains("deletion_operations"));
        assert!(candidates.contains("deletion_operations"));
        assert!(evidence.contains("object_path"));
        assert!(candidates.contains("contract_staff"));
        assert!(candidates.contains("registered"));
        assert!(candidates.contains("object_path"));
        assert!(candidates.contains("document_version_id"));
        assert!(candidates.contains("version_id"));
    }
}
mod write {
    use crate::commands::{Commands, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let decisions = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "framework_files"), "f")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "framework_companies"),
                    "c",
                    Expr::col(("c", "id")).equals(("f", "organisation_id")),
                )
                .and_where(Expr::col(("c", "reviewer")))
                .and_where(Expr::col(("f", "id")).equals(("r", "document_id")))
                .take(),
        );
        let framework_audit = Expr::col(("a", "actor_id"))
            .eq(uid())
            .and(Expr::col(("a", "action")).eq("organisation.contract_reviewed"))
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "framework_decisions"), "r")
                    .and_where(Expr::col(("r", "document_id")).equals(("a", "resource_id")))
                    .take(),
            ));
        c.install_built(
            "framework_",
            Expr::val(true),
            &[
                (
                    "decisions",
                    "document_id,approved,valid_until",
                    "private.organisation_contract_reviews r",
                    decisions,
                    "select,insert,update(approved,valid_until)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events a",
                    framework_audit,
                    "insert",
                ),
            ],
        )?;
        let contract_permission = scalar_field("contract_staff", "allowed");
        let contract_versions_audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").eq("contract.executed_version_registered"))
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "contract_versions"), "v")
                    .and_where(Expr::col(("v", "id")).equals(("audit_events", "resource_id")))
                    .and_where(Expr::col(("v", "registered_by")).eq(uid()))
                    .take(),
            ));
        let contract_notice = Expr::col("kind").eq("contract_available").and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "contract_versions"), "v")
                .and_where(Expr::col(("v", "id")).equals(("notifications", "resource_id")))
                .and_where(Expr::col(("v", "user_id")).equals(("notifications", "user_id")))
                .and_where(Expr::col(("v", "registered_by")).eq(uid()))
                .take(),
        ));
        c.install_built(
        "contract_",
        contract_permission,
        &[
            (
                "versions",
                "id,user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id",
                "public.contracts",
                Expr::val(true),
                "select,insert(user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                contract_versions_audit,
                "insert",
            ),
            (
                "notice",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                contract_notice,
                "select(id,created_at),insert(user_id,kind,resource_id)",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn framework_and_contract_writes_keep_correlated_authority() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for fragment in [
                "organisation.contract_reviewed",
                "framework_files",
                "contract_staff",
                "contract.executed_version_registered",
                "contract_available",
                "registered_by",
                "update(approved,valid_until)",
            ] {
                assert!(sql.contains(fragment), "missing {fragment}");
            }
            assert!(sql.contains("select(id,created_at),insert(user_id,kind,resource_id)"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("framework_permissions", company::framework_permissions()),
    built_view!("framework_companies", company::framework_companies()),
    built_view!("framework_evidence", documents::framework_evidence()),
    built_view!("framework_status", company::framework_status()),
    built_view!("framework_files", company::framework_files()),
    built_view!("contract_staff", accounts::contract_staff()),
    built_view!("contract_accounts", accounts::contract_accounts()),
    built_view!("contract_candidates", documents::contract_candidates()),
];

// Both callers bind v.id to d.current_version_id. Only framework evidence
// has a separately scoped organisation in its removal target set.
fn document_guard(organisation: Option<Expr>) -> Expr {
    let targets = ["owner_id", "uploaded_by", "job_id", "room_id"]
        .map(|column| Expr::col(("d", column)))
        .into_iter()
        .chain(organisation)
        .chain(std::iter::once(Expr::col(("v", "id"))));
    let operation = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("op", "status"))
                    .ne("completed")
                    .and(Expr::col(("op", "target_id")).is_in(targets))),
        )
        .take();
    let storage = Query::select()
        .expr(1)
        .from_as(("private", "deletion_storage_fences"), "fence")
        .and_where(Expr::col(("fence", "path")).equals(("v", "object_path")))
        .and_where(Expr::col(("fence", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Expr::exists(operation)
        .not()
        .and(Expr::exists(storage).not())
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn shared_removal_guard_keeps_path_and_only_evidence_organisation() {
    use sea_query::PostgresQueryBuilder;
    let render = |organisation| {
        Query::select()
            .expr(document_guard(organisation))
            .to_string(PostgresQueryBuilder)
    };
    let evidence = render(Some(Expr::col(("f", "organisation_id"))));
    let candidate = render(None);
    assert!(evidence.contains(r#""f"."organisation_id""#));
    assert!(!candidate.contains("organisation_id"));
    for sql in [evidence, candidate] {
        assert!(sql.contains(r#""op"."target_id" = "d"."id""#));
        assert!(sql.contains(r#""fence"."path" = "v"."object_path""#));
        assert!(sql.contains("'portal-clean', 'portal-quarantine'"));
    }
}
