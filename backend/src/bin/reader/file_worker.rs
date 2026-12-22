//! Offline provisioning for the dedicated file worker login. The HTTP
//! reader/writer login has no relation to this service-only scope.
#[path = "file_worker_dao.rs"]
mod dao;
pub(crate) use dao::write_website_attachments_ddl;
use std::io::{self, Write};

use sea_query::Expr;
mod access {
    //! Worker identity, edition and immutable version projections.
    use crate::commands::{setting, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    pub(super) fn installation(login: &str) -> SelectStatement {
        let now = || Func::cust("pg_catalog.statement_timestamp");
        let matches = Expr::col(("l", "terms"))
            .binary(PgBinOper::CastJsonField, "release_commit")
            .equals(("a", "release_commit"));
        let started = matches
            .clone()
            .and(Expr::col(("l", "starts_at")).lte(now()));
        let active = Expr::col(("l", "expires_at")).gt(now());
        let readable = active.clone().or(Expr::col(("l", "grace_until")).gt(now()));
        let licensed = |limit: Expr| Func::coalesce([started.clone().and(limit), Expr::val(false)]);
        Query::select()
            .column(("i", "edition"))
            .expr_as(licensed(active), "licensed_active")
            .expr_as(licensed(readable), "licensed_read")
            .column(("i", "installation_id"))
            .expr_as(setting("luminovia.file_worker_route"), "route")
            .expr_as(Expr::col(("l", "starts_at")), "licence_starts_at")
            .expr_as(Expr::col(("l", "expires_at")), "licence_expires_at")
            .expr_as(Expr::col(("l", "grace_until")), "licence_grace_until")
            .expr_as(matches, "release_matches")
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                LeftJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(
                Expr::col(("i", "installation_id"))
                    .eq(setting_uuid("luminovia.file_worker_installation")),
            )
            .and_where(crate::worker_login::worker_session(login))
            .take()
    }

    pub(super) fn guards(source: &'static str) -> SelectStatement {
        let retained = Query::select()
            .expr(1)
            .from_as(("private", "organisation_contract_files"), "f")
            .and_where(Expr::col(("f", "document_id")).equals(("v", "document_id")))
            .and_where(Expr::col(("f", "retained_at")).is_not_null())
            .take();
        let linked = |table: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("public", table))
                    .and_where(Expr::col("document_version_id").equals(("v", "id")))
                    .take(),
            )
        };
        Query::select()
            .expr_as(Expr::exists(retained), "retained")
            .expr_as(linked("contracts").or(linked("invoices")), "linked")
            .from_as(("private", source), "target")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("target", "id")),
            )
            .take()
    }
}
pub(super) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)?;
    dao::write_read_view(
        out,
        "file_worker_installation",
        access::installation(login),
        false,
    )?;
    dao::write_website_attachments_ddl(out)?;
    for (name, query) in reads() {
        dao::write_read_view(out, &format!("file_worker_{name}"), query, false)?;
    }
    for (name, query, grants) in writes() {
        dao::write_scoped_mutation_view(out, name, query, grants)?;
    }
    version_guards(
        out,
        "file_worker_scan_version",
        "file_worker_version_guards",
    )
}

/// The source is the worker's existing, lease-bound write view. Expose
/// exactly two facts about that version and no commercial record contents.
pub(super) fn version_guards(
    out: &mut impl Write,
    source: &'static str,
    name: &'static str,
) -> io::Result<()> {
    dao::write_read_view(out, name, access::guards(source), true)
}

mod audits {
    use crate::commands::distinct;
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    use super::column;
    fn source(table: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", table), "a")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                column("p", "id")
                    .equals(("a", "actor_id"))
                    .and(column("p", "active")),
            )
            .take()
    }
    fn audit(fields: &[&'static str], gate: Expr) -> SelectStatement {
        Query::select()
            .columns(fields.iter().copied())
            .from(("public", "audit_events"))
            .and_where(gate)
            .take()
    }
    fn evidence_audit() -> SelectStatement {
        let details = column("audit_events", "details");
        let action = column("audit_events", "action");
        let encoded = Func::cust("jsonb_build_object")
            .arg("version_id")
            .arg(column("a", "version_id"));
        let expense = column("a", "kind")
            .eq("expense")
            .and(action.clone().eq("expense.receipt_downloaded"))
            .and(details.clone().eq(encoded));
        let others = [
            ("certificate", "qualification.evidence_downloaded"),
            ("contract", "contract.review_downloaded"),
            ("organisation_contract", "organisation.contract_downloaded"),
        ]
        .map(|(kind, action)| Expr::tuple([Expr::val(kind), Expr::val(action)]));
        let download = details
            .eq(Expr::val("{}").cast_as("jsonb"))
            .and(Expr::tuple([column("a", "kind"), action]).is_in(others));
        let gate = source("file_worker_evidence")
            .and_where(column("a", "route").eq("record_evidence_download"))
            .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
            .and_where(column("audit_events", "resource_id").equals(("a", "attachment_id")))
            .and_where(expense.or(download))
            .take();
        audit(
            &["actor_id", "action", "resource_id", "details"],
            Expr::exists(gate),
        )
    }
    fn file_audit() -> SelectStatement {
        let digest = Func::cust("nullif")
            .arg(column("a", "digest"))
            .arg("")
            .into();
        let gate = source("file_worker_request")
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                column("d", "id")
                    .equals(("a", "document_id"))
                    .and(column("d", "deleted_at").is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                column("v", "document_id")
                    .equals(("d", "id"))
                    .and(column("v", "id").equals(("a", "version_id")))
                    .and(column("v", "status").eq("clean")),
            )
            .and_where(column("a", "route").eq("record_document_download"))
            .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
            .and_where(column("audit_events", "resource_id").equals(("d", "id")))
            .and_where(distinct(column("v", "sha256"), digest).not())
            .and_where(
                column("d", "scope")
                    .is_in(["personal", "job_before", "job_after"])
                    .and(column("d", "kind").is_in([
                        "material",
                        "invoice",
                        "participant_submission",
                    ]))
                    .not(),
            )
            .take();
        audit(
            &["actor_id", "action", "resource_id"],
            Expr::col("action")
                .eq("document.downloaded")
                .and(Expr::exists(gate)),
        )
    }
    fn source_audit() -> SelectStatement {
        let claim = Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .and_where(column("c", "job_id").equals(("j", "id")))
            .and_where(column("c", "lecturer_id").equals(("p", "id")))
            .and_where(column("c", "status").eq("confirmed"))
            .take();
        let manage = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "rp",
                column("rp", "role").equals(("u", "role")),
            )
            .and_where(column("u", "user_id").equals(("p", "id")))
            .and_where(column("rp", "permission").eq("jobs.manage"))
            .take();
        let gate = source("file_worker_request")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                column("j", "id").equals(("a", "document_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                column("r", "id").equals(("j", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                column("t", "id").equals(("r", "template_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "building_block_sources"),
                "s",
                column("s", "building_block_id")
                    .equals(("t", "building_block_id"))
                    .and(column("s", "id").equals(("a", "attachment_id"))),
            )
            .and_where(column("a", "route").eq("record_job_source_download"))
            .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
            .and_where(column("audit_events", "resource_id").equals(("j", "id")))
            .and_where(
                column("audit_events", "details").eq(Func::cust("jsonb_build_object")
                    .arg("source_id")
                    .arg(column("s", "id"))),
            )
            .and_where(Expr::exists(claim).or(Expr::exists(manage)))
            .take();
        audit(
            &["actor_id", "action", "resource_id", "details"],
            Expr::col("action")
                .eq("job.source_downloaded")
                .and(Expr::exists(gate)),
        )
    }
    fn admin_audit() -> SelectStatement {
        let actor = Query::select()
            .column("id")
            .from(("private", "file_worker_audit_profile"))
            .take();
        let resource = Query::select()
            .column("document_id")
            .from(("private", "file_worker_request"))
            .and_where(Expr::col("route").eq("record_admin_file_download"))
            .take();
        Query::select()
            .columns(["actor_id", "action", "resource_id"])
            .from(("private", "administration_activity"))
            .and_where(Expr::col("action").eq("document.file_downloaded"))
            .and_where(Expr::col("actor_id").in_subquery(actor))
            .and_where(Expr::col("resource_id").in_subquery(resource))
            .take()
    }
    pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
        vec![
            ("evidence_audit", evidence_audit(), "insert"),
            ("file_audit", file_audit(), "insert"),
            ("source_audit", source_audit(), "insert"),
            ("admin_audit", admin_audit(), "insert"),
        ]
    }
}
mod contracts {
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    use super::column;
    fn origin() -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", "file_worker_origin"), "a")
            .take()
    }
    fn complete() -> SelectStatement {
        origin()
            .and_where(column("a", "route").eq("complete_document_upload"))
            .and_where(column("a", "kind").eq("organisation_contract"))
            .take()
    }
    pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let contract = complete()
            .and_where(
                column("a", "document_id").equals(("organisation_contract_files", "document_id")),
            )
            .and_where(
                column("a", "version_id").equals(("organisation_contract_files", "version_id")),
            )
            .take();
        let role = complete()
            .and_where(column("a", "uploader_id").equals(("user_roles", "user_id")))
            .take();
        let permission = Query::select()
            .expr(1)
            .from_as(("private", "file_worker_contract_roles"), "r")
            .and_where(column("r", "role").equals(("role_permissions", "role")))
            .take();
        let membership = origin()
            .join_as(
                InnerJoin,
                ("private", "file_worker_contract"),
                "b",
                column("b", "document_id")
                    .equals(("a", "document_id"))
                    .and(column("b", "version_id").equals(("a", "version_id"))),
            )
            .and_where(
                column("a", "uploader_id").equals(("client_organisation_memberships", "user_id")),
            )
            .and_where(column("b", "shared_with_company"))
            .and_where(
                column("b", "organisation_id")
                    .equals(("client_organisation_memberships", "organisation_id")),
            )
            .take();
        let company = Query::select()
            .expr(1)
            .from(("private", "file_worker_contract"))
            .and_where(Expr::col("organisation_id").equals(("organisations", "id")))
            .take();
        let deletion = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(column("op", "target_id").equals(("organisations", "id")))
            .and_where(column("op", "kind").eq("organisation"))
            .take();
        vec![
            (
                "contract",
                Query::select()
                    .columns([
                        "document_id",
                        "version_id",
                        "organisation_id",
                        "expected_sha256",
                        "retained_at",
                        "shared_with_company",
                    ])
                    .from(("private", "organisation_contract_files"))
                    .and_where(Expr::exists(contract))
                    .take(),
                "select,update(retained_at)",
            ),
            (
                "contract_roles",
                Query::select()
                    .column("role")
                    .from(("public", "user_roles"))
                    .and_where(Expr::exists(role))
                    .take(),
                "select,update(role)",
            ),
            (
                "contract_permissions",
                Query::select()
                    .columns(["role", "permission"])
                    .from(("public", "role_permissions"))
                    .and_where(
                        Expr::col("permission").is_in(["organisations.manage", "contracts.manage"]),
                    )
                    .and_where(Expr::exists(permission))
                    .take(),
                "select,update(role)",
            ),
            (
                "contract_membership",
                Query::select()
                    .column("user_id")
                    .from(("public", "client_organisation_memberships"))
                    .and_where(Expr::col("removed_at").is_null())
                    .and_where(Expr::exists(membership))
                    .take(),
                "select,update(user_id)",
            ),
            (
                "contract_company",
                Query::select()
                    .column("id")
                    .from(("public", "organisations"))
                    .and_where(Expr::col("archived_at").is_null())
                    .and_where(Expr::exists(company))
                    .and_where(Expr::exists(deletion).not())
                    .take(),
                "select,update(id)",
            ),
        ]
    }
}
mod evidence {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn evidence_row(
        schema: &'static str,
        relation: &'static str,
        alias: &'static str,
        filter: Expr,
    ) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, relation), alias)
                .and_where(filter)
                .take(),
        )
    }

    pub(super) fn evidence() -> SelectStatement {
        let avatar = Expr::col(("a", "kind"))
            .eq("avatar")
            .and(Expr::col(("d", "kind")).eq("avatar"))
            .and(Expr::col(("d", "scope")).eq("personal"))
            .and(Expr::col(("d", "owner_id")).equals(("a", "attachment_id")))
            .and(evidence_row(
                "public",
                "profile_avatars",
                "x",
                Expr::col(("x", "user_id"))
                    .equals(("a", "attachment_id"))
                    .and(Expr::col(("x", "document_version_id")).equals(("v", "id"))),
            ));
        let certificate = Expr::col(("a", "kind"))
            .eq("certificate")
            .and(Expr::col(("d", "kind")).eq("certificate"))
            .and(Expr::col(("d", "scope")).eq("personal"))
            .and(evidence_row(
                "private",
                "qualification_evidence",
                "x",
                Expr::col(("x", "id"))
                    .equals(("a", "attachment_id"))
                    .and(Expr::col(("x", "document_version_id")).equals(("v", "id")))
                    .and(Expr::col(("x", "user_id")).equals(("d", "owner_id")))
                    .and(Expr::col(("x", "withdrawn_at")).is_null())
                    .and(Expr::col(("x", "sha256")).equals(("v", "sha256"))),
            ));
        let contract = Expr::col(("a", "kind"))
            .eq("contract")
            .and(Expr::col(("d", "kind")).eq("contract"))
            .and(Expr::col(("d", "scope")).eq("personal"))
            .and(Expr::col(("v", "id")).equals(("a", "attachment_id")));
        let organisation_contract = Expr::col(("a", "kind"))
            .eq("organisation_contract")
            .and(Expr::col(("d", "kind")).eq("organisation_contract"))
            .and(Expr::col(("d", "id")).equals(("a", "attachment_id")))
            .and(evidence_row(
                "private",
                "organisation_contract_files",
                "x",
                Expr::col(("x", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("x", "version_id")).equals(("v", "id")))
                    .and(Expr::col(("x", "expected_sha256")).equals(("v", "sha256"))),
            ));
        let expense = Expr::col(("a", "kind"))
            .eq("expense")
            .and(Expr::col(("v", "sha256")).equals(("a", "digest")))
            .and(Expr::col(("d", "kind")).eq("expense_receipt"))
            .and(evidence_row(
                "private",
                "expense_receipt_reservations",
                "x",
                Expr::col(("x", "expense_id"))
                    .equals(("a", "attachment_id"))
                    .and(Expr::col(("x", "version_id")).equals(("v", "id")))
                    .and(Expr::col(("x", "expected_sha256")).equals(("v", "sha256"))),
            ));
        let course = Expr::col(("a", "kind"))
            .eq("course")
            .and(Expr::col(("v", "sha256")).equals(("a", "digest")))
            .and(
                evidence_row(
                    "private",
                    "course_teaching_outlines",
                    "x",
                    Expr::col(("x", "version_id")).equals(("v", "id")),
                )
                .or(evidence_row(
                    "private",
                    "course_resources",
                    "x",
                    Expr::col(("x", "version_id"))
                        .equals(("v", "id"))
                        .and(Expr::col(("x", "category")).eq("material")),
                ))
                .or(evidence_row(
                    "private",
                    "course_exam_documents",
                    "x",
                    Expr::col(("x", "version_id")).equals(("v", "id")),
                )),
            );
        let website = evidence_row(
            "private",
            "file_worker_website_attachments",
            "w",
            Expr::col(("w", "document_id")).equals(("d", "id")),
        );
        Query::select()
            .columns([
                ("a", "actor_id"),
                ("a", "route"),
                ("a", "attachment_id"),
                ("a", "kind"),
                ("a", "version_id"),
                ("v", "document_id"),
                ("d", "owner_id"),
                ("d", "scope"),
            ])
            .expr_as(Expr::col(("d", "kind")), "document_kind")
            .columns([
                ("v", "object_path"),
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("v", "sha256"),
            ])
            .from_as(("private", "file_worker_request"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "version_id"))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "file_worker_fence_facts"),
                "f",
                Expr::col(("f", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("f", "operation_fence")).not())
                    .and(Expr::col(("f", "storage_fence")).not()),
            )
            .and_where(
                Expr::col(("a", "route"))
                    .is_in(["file_evidence_metadata", "record_evidence_download"]),
            )
            .and_where(
                Expr::col(("a", "edition"))
                    .eq("internal")
                    .or(Expr::col(("a", "licensed_read"))
                        .and(Expr::col(("a", "kind")).is_in(["course", "avatar"]))),
            )
            .and_where(website.not())
            .and_where(
                avatar
                    .or(certificate)
                    .or(contract)
                    .or(organisation_contract)
                    .or(expense)
                    .or(course),
            )
            .take()
    }
}
mod mutations {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(query: SelectStatement) -> Expr {
        Expr::exists(query)
    }

    pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let installation = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_installation"), "a")
            .and_where(Expr::col(("a", "route")).eq("complete_document_upload"))
            .and_where(Expr::col(("a", "licensed_active")))
            .and_where(
                Expr::col(("a", "installation_id"))
                    .equals(("installation_identity", "installation_id")),
            )
            .take();
        let begin = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_request"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("a", "document_id"))),
            )
            .and_where(Expr::col(("a", "route")).eq("deletion_upload_begin"))
            .and_where(Expr::col(("a", "document_id")).equals(("documents", "id")))
            .take();

        let end_lease = Expr::col(("a", "route"))
            .eq("deletion_upload_end")
            .and(Expr::col(("a", "lease_id")).equals(("deletion_upload_leases", "id")));
        let begin_lease = Expr::col(("a", "route"))
            .eq("deletion_upload_begin")
            .and(Expr::col(("a", "document_id")).equals(("deletion_upload_leases", "document_id")))
            .and(Expr::col(("a", "version_id")).equals(("deletion_upload_leases", "version_id")));
        let active_lease = Expr::col(("a", "route"))
            .is_in(super::scope::SCAN)
            .and(Expr::col(("a", "lease_id")).equals(("deletion_upload_leases", "id")))
            .and(Expr::col(("a", "document_id")).equals(("deletion_upload_leases", "document_id")))
            .and(Expr::col(("a", "version_id")).equals(("deletion_upload_leases", "version_id")));
        let lease = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_request"), "a")
            .and_where(end_lease.or(begin_lease).or(active_lease))
            .take();

        let uploaders = Query::select()
            .column("uploader_id")
            .from(("private", "file_worker_origin"))
            .take();
        let lease_exists = || {
            exists(
                Query::select()
                    .expr(1)
                    .from(("private", "file_worker_lease"))
                    .take(),
            )
        };
        let scan_document = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_origin"), "a")
            .and_where(Expr::col(("a", "document_id")).equals(("documents", "id")))
            .and_where(Expr::col(("a", "version_id")).equals(("documents", "current_version_id")))
            .and_where(lease_exists())
            .take();

        let scan_version = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_origin"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("a", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("a", "version_id")))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::col(("a", "version_id")).equals(("document_versions", "id")))
            .and_where(Expr::col(("a", "uploader_id")).equals(("document_versions", "uploaded_by")))
            .and_where(Expr::col(("a", "academy_intake")).not())
            .and_where(Expr::col(("a", "course_submission")).not())
            .and_where(
                Expr::col(("a", "kind"))
                    .ne("invoice")
                    .or(Expr::col(("a", "route")).ne("complete_document_upload")),
            )
            .and_where(lease_exists())
            .take();

        let clean_audit = Expr::col(("a", "verdict")).eq("clean").and(
            Expr::col(("audit_events", "action"))
                .is_in(["document.format_validated", "document.scan_clean"]),
        );
        let rejected_audit = Expr::col(("a", "verdict"))
            .eq("rejected")
            .and(Expr::col(("audit_events", "action")).eq("document.scan_rejected"));
        let scan_audit = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "file_worker_origin"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("a", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("a", "version_id")))
                    .and(Expr::col(("d", "status")).equals(("a", "verdict"))),
            )
            .and_where(Expr::col(("a", "uploader_id")).equals(("audit_events", "actor_id")))
            .and_where(Expr::col(("a", "document_id")).equals(("audit_events", "resource_id")))
            .and_where(clean_audit.or(rejected_audit))
            .and_where(lease_exists())
            .take();

        vec![
            (
                "lock_installation",
                Query::select()
                    .column("singleton")
                    .from(("private", "installation_identity"))
                    .and_where(Expr::col("singleton"))
                    .and_where(Expr::col("edition").ne("internal"))
                    .and_where(exists(installation))
                    .take(),
                "select,update(singleton)",
            ),
            (
                "begin_document",
                Query::select()
                    .column("id")
                    .from(("public", "documents"))
                    .and_where(exists(begin))
                    .take(),
                "select,update(id)",
            ),
            (
                "lease",
                Query::select()
                    .columns(["id", "document_id", "version_id"])
                    .from(("private", "deletion_upload_leases"))
                    .and_where(exists(lease))
                    .take(),
                "select,update(id),insert(document_id,version_id),delete",
            ),
            (
                "profile",
                Query::select()
                    .column("id")
                    .from(("public", "profiles"))
                    .and_where(Expr::col("active"))
                    .and_where(Expr::col("id").in_subquery(uploaders))
                    .take(),
                "select,update(id)",
            ),
            (
                "scan_document",
                Query::select()
                    .columns(["id", "status"])
                    .from(("public", "documents"))
                    .and_where(Expr::col("deleted_at").is_null())
                    .and_where(exists(scan_document))
                    .take(),
                "select,update(status)",
            ),
            (
                "scan_version",
                Query::select()
                    .columns(["id", "status", "sha256", "scanner_version"])
                    .from(("public", "document_versions"))
                    .and_where(exists(scan_version))
                    .take(),
                "select,update(status,sha256,scanner_version)",
            ),
            (
                "scan_audit",
                Query::select()
                    .columns(["actor_id", "action", "resource_id"])
                    .from(("public", "audit_events"))
                    .and_where(exists(scan_audit))
                    .take(),
                "insert",
            ),
        ]
    }
}
#[path = "file_worker/paths.rs"]
mod paths;
mod scope {
    use crate::commands::{setting, setting_uuid};
    use sea_query::JoinType::{InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) const SCAN: [&str; 3] = [
        "start_document_upload_scan",
        "complete_document_upload",
        "record_document_upload_scan_failure",
    ];
    use super::column;
    pub(super) fn request() -> SelectStatement {
        let round: Expr = Func::cust("nullif")
            .arg(setting("luminovia.file_worker_round"))
            .arg("")
            .into();
        Query::select()
            .columns([
                ("i", "edition"),
                ("i", "licensed_active"),
                ("i", "licensed_read"),
                ("i", "installation_id"),
                ("i", "route"),
            ])
            .expr_as(
                setting_uuid("luminovia.file_worker_document"),
                "document_id",
            )
            .expr_as(setting_uuid("luminovia.file_worker_version"), "version_id")
            .expr_as(setting_uuid("luminovia.file_worker_lease"), "lease_id")
            .expr_as(setting_uuid("luminovia.file_worker_actor"), "actor_id")
            .expr_as(setting_uuid("luminovia.file_worker_run"), "run_id")
            .expr_as(round.cast_as("integer"), "round_number")
            .expr_as(
                setting_uuid("luminovia.file_worker_attachment"),
                "attachment_id",
            )
            .expr_as(setting("luminovia.file_worker_kind"), "kind")
            .expr_as(setting("luminovia.file_worker_hash"), "digest")
            .expr_as(setting("luminovia.file_worker_verdict"), "verdict")
            .from_as(("private", "file_worker_installation"), "i")
            .take()
    }
    pub(super) fn fence_facts() -> SelectStatement {
        let target = column("op", "target_id");
        let kind = column("op", "kind");
        let operations = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                kind.clone()
                    .eq("document")
                    .and(target.clone().equals(("d", "id")))
                    .or(column("op", "status").ne("completed").and(
                        kind.clone()
                            .eq("account")
                            .and(
                                target
                                    .clone()
                                    .is_in([column("d", "owner_id"), column("d", "uploaded_by")]),
                            )
                            .or(kind
                                .clone()
                                .eq("job")
                                .and(target.clone().equals(("d", "job_id"))))
                            .or(kind.eq("chat_room").and(target.equals(("d", "room_id")))),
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
                column("f", "path")
                    .equals(("v", "object_path"))
                    .and(column("f", "bucket").is_in(["portal-clean", "portal-quarantine"])),
            )
            .and_where(column("v", "document_id").equals(("d", "id")))
            .take();
        Query::select()
            .expr_as(column("d", "id"), "document_id")
            .expr_as(Expr::exists(operations), "operation_fence")
            .expr_as(Expr::exists(storage), "storage_fence")
            .from_as(("private", "file_worker_request"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                column("v", "id").equals(("a", "version_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                column("d", "id").equals(("v", "document_id")),
            )
            .and_where(
                column("a", "route")
                    .is_in(["deletion_upload_begin", SCAN[0], SCAN[1], SCAN[2]])
                    .and(column("a", "document_id").equals(("d", "id")))
                    .or(column("a", "route").is_in([
                        "learning_file_storage_path",
                        "course_submission_storage_path",
                        "file_evidence_metadata",
                        "record_evidence_download",
                    ])),
            )
            .take()
    }
    pub(super) fn origin() -> SelectStatement {
        let linked = |table| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", table), "x")
                    .and_where(column("x", "version_id").equals(("v", "id")))
                    .take(),
            )
        };
        Query::select()
            .columns([("a", "route"), ("a", "verdict"), ("a", "lease_id")])
            .expr_as(column("d", "id"), "document_id")
            .expr_as(column("v", "id"), "version_id")
            .expr_as(column("v", "uploaded_by"), "uploader_id")
            .column(("d", "kind"))
            .expr_as(linked("academy_course_material_intake"), "academy_intake")
            .expr_as(linked("course_submissions"), "course_submission")
            .expr_as(column("p", "expected_sha256"), "portfolio_sha")
            .expr_as(column("s", "expected_sha256"), "scorm_sha")
            .expr_as(column("h", "expected_sha256"), "h5p_sha")
            .expr_as(column("e", "expected_sha256"), "expense_sha")
            .expr_as(
                column("s", "withdrawn_at")
                    .is_not_null()
                    .or(column("h", "withdrawn_at").is_not_null()),
                "package_withdrawn",
            )
            .from_as(("private", "file_worker_request"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                column("v", "id")
                    .equals(("a", "version_id"))
                    .and(column("v", "document_id").equals(("a", "document_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                column("d", "id").equals(("v", "document_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "learning_portfolio_uploads"),
                "p",
                column("p", "version_id").equals(("v", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_scorm_packages"),
                "s",
                column("s", "version_id").equals(("v", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_h5p_packages"),
                "h",
                column("h", "version_id").equals(("v", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "expense_receipt_reservations"),
                "e",
                column("e", "version_id").equals(("v", "id")),
            )
            .and_where(column("a", "route").is_in(SCAN))
            .take()
    }
    pub(super) fn retained() -> SelectStatement {
        Query::select()
            .column(("f", "document_id"))
            .from_as(("private", "file_worker_origin"), "a")
            .join_as(
                InnerJoin,
                ("private", "organisation_contract_files"),
                "f",
                column("f", "document_id").equals(("a", "document_id")),
            )
            .and_where(column("f", "retained_at").is_not_null())
            .take()
    }
    pub(super) fn audit_profile() -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .from_as(("private", "file_worker_request"), "a")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                column("p", "id")
                    .equals(("a", "actor_id"))
                    .and(column("p", "active")),
            )
            .and_where(column("a", "route").eq("record_admin_file_download"))
            .and_where(column("a", "document_id").is_not_null())
            .take()
    }
}
fn reads() -> Vec<(&'static str, sea_query::SelectStatement)> {
    vec![
        ("request", scope::request()),
        ("fence_facts", scope::fence_facts()),
        ("origin", scope::origin()),
        ("retained", scope::retained()),
        ("audit_profile", scope::audit_profile()),
        ("learning_path", paths::learning_path()),
        ("submission_path", paths::submission_path()),
        ("evidence", evidence::evidence()),
        ("wiki_path", paths::wiki_path()),
    ]
}

fn writes() -> Vec<(&'static str, sea_query::SelectStatement, &'static str)> {
    let mut statements = mutations::writes();
    statements.extend(contracts::writes());
    statements.extend(audits::writes());
    statements
}

fn column(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

#[test]
fn file_worker_installer_scopes_writes_and_keeps_website_registry_private() {
    for invalid in [
        "",
        "service_role",
        "authenticated",
        "postgres",
        "file-worker",
        "a;",
    ] {
        let mut output = Vec::new();
        assert!(service_views(&mut output, invalid).is_err());
        assert!(output.is_empty());
    }
    let mut output = Vec::new();
    service_views(&mut output, "file_worker_login").unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains(r#""public"."profile_avatars""#));
    assert!(!sql.contains("grant select on private.file_worker_website_attachments"));
    for (name, _, grants) in writes() {
        let key = format!("create or replace view private.file_worker_{name} ");
        let view = sql.split_once(&key).unwrap().1.split_once(';').unwrap().0;
        assert!(
            view.contains(r#""private"."file_worker_installation""#),
            "{name}"
        );
        assert!(view.contains("with local check option"), "{name}");
        assert!(sql.contains(&format!(
            "grant {grants} on private.file_worker_{name} to service_role;"
        )));
    }
}
