//! Strict registries take precedence over ordinary ownership. A personal
//! annotation is always joined by both document and authenticated account.
use super::{
    Projection,
    commands::{Commands, uid},
};
use crate::file_receipts;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
mod catalogue {
    //! Searchable document catalogue and version projections for file administration.
    use crate::commands::{path, uid};
    use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn filing_catalog() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "id"),
                ("d", "owner_id"),
                ("d", "uploaded_by"),
                ("d", "scope"),
                ("d", "kind"),
                ("d", "room_id"),
                ("d", "job_id"),
                ("d", "original_name"),
                ("d", "mime_type"),
                ("d", "size_bytes"),
                ("d", "status"),
                ("d", "current_version_id"),
                ("d", "created_at"),
                ("d", "deleted_at"),
                ("d", "client_id"),
            ])
            .expr_as(Expr::col(("own", "id")).is_null(), "current_only")
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::LeftJoin,
                ("private", "filing_visible"),
                "own",
                Expr::col(("own", "id")).equals(("d", "id")),
            )
            .and_where(path().eq("/rpc/document_index"))
            .and_where(
                Expr::col(("own", "id")).is_not_null().or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "filing_shared"), "x")
                        .and_where(Expr::col(("x", "id")).equals(("d", "id")))
                        .take(),
                )),
            )
            .take()
    }

    pub(super) fn filing_versions() -> SelectStatement {
        Query::select()
            .columns([
                ("v", "id"),
                ("v", "document_id"),
                ("v", "version"),
                ("v", "status"),
                ("v", "created_at"),
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("v", "sha256"),
                ("d", "owner_id"),
                ("d", "kind"),
                ("d", "scope"),
                ("d", "job_id"),
            ])
            .expr_as(Expr::col(("d", "status")), "document_status")
            .column(("d", "current_version_id"))
            .from_as(("private", "filing_catalog"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id")).equals(("d", "id")),
            )
            .and_where(
                Expr::col(("d", "current_only"))
                    .not()
                    .or(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
            )
            .take()
    }

    pub(super) fn filing_search() -> SelectStatement {
        Query::select()
            .column(("d", Asterisk))
            .expr_as(Expr::col(("o", "tags")), "personal_tags")
            .expr_as(Expr::col(("o", "folder")), "personal_folder")
            .expr_as(Expr::col(("o", "version")), "personal_version")
            .from_as(("private", "filing_visible"), "d")
            .join_as(
                JoinType::LeftJoin,
                ("private", "document_organisation"),
                "o",
                Expr::col(("o", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("o", "user_id")).eq(uid())),
            )
            .and_where(path().eq("/rpc/document_discovery"))
            .take()
    }
}
mod course {
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn filing_outline() -> SelectStatement {
        let active_sessions = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_sessions"), "s")
            .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("s", "ends_at")).gt(sea_query::Func::cust("pg_catalog.now")))
            .take();
        let assignment = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "lecturer_id")).eq(Expr::col(("a", "id"))))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("s", "released_at")).is_null()),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("j", "status")).ne("archived"))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .expr_as(Expr::col(("v", "id")), "version_id")
            .expr_as(Expr::col(("d", "id")), "document_id")
            .from_as(("private", "filing_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "version_key"))
                    .and(Expr::col(("v", "uploaded_by")).equals(("a", "id")))
                    .and(Expr::col(("v", "status")).eq("clean"))
                    .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "unfenced")).eq(true))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::col(("d", "owner_id")).equals(("a", "id")))
                    .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))
                    .and(Expr::col(("d", "scope")).eq("personal"))
                    .and(Expr::col(("d", "kind")).eq("material")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/save_course_teaching_outline"))
            .and_where(Expr::col(("a", "internal")).eq(true))
            .and_where(
                Expr::col(("a", "teacher"))
                    .eq(true)
                    .or(Expr::col(("a", "jobs"))
                        .eq(true)
                        .and(reader_role(&["admin"]))),
            )
            .and_where(Expr::exists(active_sessions))
            .and_where(Expr::exists(assignment))
            .take()
    }
    pub(super) fn filing_course() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "organisation_id"),
                ("a", "internal"),
                ("c", "installed_release"),
                ("c", "edition"),
                ("a", "session_key"),
                ("a", "version_key"),
            ])
            .from_as(("private", "filing_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_context"),
                "c",
                Expr::col(("c", "id")).equals(("a", "target")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "id"))
                    .equals(("a", "session_key"))
                    .and(Expr::col(("s", "course_run_id")).equals(("c", "id"))),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/attach_course_session_evidence"))
            .and_where(Expr::col(("c", "premium")).eq(true))
            .and_where(Expr::col(("c", "writable")).eq(true))
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client")).and(
                        Expr::col(("a", "internal")).or(reader_role(&[
                            "management",
                            "lecturer",
                            "senior_lecturer",
                        ])
                        .not()),
                    )),
            )
            .take()
    }

    fn reader_role(roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(roles.iter().copied()))
                .take(),
        )
    }
}
mod identity {
    //! Actor route pins and role constrained certificate target scope.
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    fn grant(permission: &'static str) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").eq(permission))
                .take(),
        )
    }

    fn role(role_name: &'static str) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq(role_name))
                .take(),
        )
    }

    pub(super) fn filing_actor() -> SelectStatement {
        let internal_routes = path().is_in([
            "/rpc/document_discovery",
            "/rpc/unified_search",
            "/rpc/export_chat_archive",
            "/rpc/read_chat_archive",
            "/rpc/rename_document",
            "/rpc/save_document_organisation",
            "/rpc/save_course_teaching_outline",
        ]);
        let shared_routes = path().is_in([
            "/rpc/attach_course_session_evidence",
            "/rpc/file_delivery_metadata",
            "/rpc/document_index",
        ]);
        Query::select()
            .column(("a", "id"))
            .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
            .expr_as(path(), "route")
            .expr_as(setting_uuid("luminovia.filing_target"), "target")
            .expr_as(setting_uuid("luminovia.filing_version"), "version_key")
            .expr_as(setting_uuid("luminovia.filing_session"), "session_key")
            .expr_as(grant("jobs.manage"), "jobs")
            .expr_as(
                exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "reader_roles"))
                        .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                        .take(),
                ),
                "teacher",
            )
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(grant("support.manage"), "support")
            .expr_as(grant("users.manage"), "users")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "operational")))
            .and_where(
                Expr::col(("i", "edition"))
                    .eq("internal")
                    .and(internal_routes)
                    .or(shared_routes),
            )
            .take()
    }

    fn target_has_role(roles: &'static [&'static str]) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
                .take(),
        )
    }

    pub(super) fn filing_certificate_targets() -> SelectStatement {
        let lecturer = target_has_role(&["lecturer", "senior_lecturer"]);
        let authority = role("owner")
            .or(role("admin").and(target_has_role(&["owner"]).not()))
            .or(role("management").and(target_has_role(&["owner", "admin", "management"]).not()));
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::CrossJoin,
                ("private", "filing_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(Expr::col(("a", "users")))
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
            .and_where(grant("qualifications.verify"))
            .and_where(grant("users.roles.manage"))
            .and_where(lecturer)
            .and_where(authority)
            .take()
    }
}
#[path = "files_admin/visibility.rs"]
mod visibility;
mod write {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let restricted_routes = [
            "/rpc/document_index",
            "/rpc/file_delivery_metadata",
            "/rpc/document_discovery",
            "/rpc/unified_search",
            "/rpc/export_chat_archive",
            "/rpc/read_chat_archive",
        ];
        let audit_action = |route, field, action| {
            Expr::col(("a", "route"))
                .eq(route)
                .and(Expr::col("resource_id").equals(("a", field)))
                .and(action)
        };
        let actions = || Expr::col("action");
        let matches = audit_action(
            "/rpc/rename_document",
            "target",
            actions().is_in(["document.deleted", "document.renamed"]),
        )
        .or(audit_action(
            "/rpc/save_document_organisation",
            "target",
            actions().eq("document.personal_organisation_changed"),
        ))
        .or(audit_action(
            "/rpc/save_course_teaching_outline",
            "target",
            actions().eq("course.teaching_outline_saved"),
        ))
        .or(audit_action(
            "/rpc/attach_course_session_evidence",
            "session_key",
            actions().eq("course.attendance_evidence_attached"),
        ));
        let audit_route = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "filing_actor"), "a")
                .and_where(matches)
                .take(),
        );
        let actor_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "filing_actor"))
                .and_where(Expr::col("route").is_not_in(restricted_routes))
                .take(),
        );
        c.install_built(
            "filing_",
            actor_gate,
            &[
                (
                    "actor_lock",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id").eq(uid()).and(audit_route),
                    "insert",
                ),
            ],
        )?;

        let visible = Query::select()
            .column("id")
            .from(("private", "filing_visible"))
            .take();
        let targets = Query::select()
            .column("id")
            .from(("private", "filing_certificate_targets"))
            .take();
        c.install_built(
            "filing_",
            path().eq("/rpc/rename_document"),
            &[
                (
                    "owned",
                    "id,original_name,deleted_at",
                    "public.documents",
                    Expr::col("id")
                        .in_subquery(visible.clone())
                        .and(Expr::col("owner_id").eq(uid())),
                    "select,update(original_name,deleted_at)",
                ),
                (
                    "archive",
                    "id,deleted_at",
                    "public.documents",
                    Expr::col("id")
                        .in_subquery(visible.clone())
                        .and(Expr::col("owner_id").ne(uid()))
                        .and(Expr::col("scope").is_in(["job_before", "job_after"]))
                        .and(Expr::col("kind").eq("material"))
                        .and(Expr::col("job_id").is_not_null())
                        .and(Expr::SubQuery(
                            None,
                            Box::new(
                                Query::select()
                                    .column("jobs")
                                    .from(("private", "filing_actor"))
                                    .take()
                                    .into(),
                            ),
                        )),
                    "select,update(deleted_at)",
                ),
                (
                    "managed",
                    "id,original_name,deleted_at",
                    "public.documents",
                    Expr::col("id")
                        .in_subquery(visible)
                        .and(Expr::col("owner_id").ne(uid()))
                        .and(Expr::col("scope").eq("personal"))
                        .and(Expr::col("kind").is_in(["cv", "certificate"]))
                        .and(Expr::col("owner_id").in_subquery(targets)),
                    "select,update(original_name,deleted_at)",
                ),
            ],
        )?;

        let protected = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "v")
            .and_where(Expr::col(("v", "document_id")).equals(("documents", "id")))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "contracts"), "c")
                        .and_where(Expr::col(("c", "document_version_id")).equals(("v", "id")))
                        .take(),
                )
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "invoices"), "i")
                        .and_where(Expr::col(("i", "document_version_id")).equals(("v", "id")))
                        .take(),
                )),
            )
            .take();
        c.install_built(
            "filing_",
            path().eq("/rpc/rename_document"),
            &[(
                "protected",
                "id",
                "public.documents",
                Expr::col("id")
                    .in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "filing_owned"))
                            .union(
                                sea_query::UnionType::All,
                                Query::select()
                                    .column("id")
                                    .from(("private", "filing_archive"))
                                    .take(),
                            )
                            .union(
                                sea_query::UnionType::All,
                                Query::select()
                                    .column("id")
                                    .from(("private", "filing_managed"))
                                    .take(),
                            )
                            .take(),
                    )
                    .and(Expr::exists(protected)),
                "select(id)",
            )],
        )?;

        c.install_built("filing_", path().eq("/rpc/save_document_organisation"), &[
        ("label_lock", "id", "public.documents", Expr::col("id").in_subquery(Query::select().column("id").from(("private", "filing_visible")).take()).and(Expr::col("deleted_at").is_null()), "select,update(id)"),
        ("labels", "user_id,document_id,tags,folder,version,updated_at", "private.document_organisation", Expr::col("user_id").eq(uid()).and(Expr::col("document_id").in_subquery(Query::select().column("id").from(("private", "filing_visible")).take())), "select,insert(user_id,document_id,tags,folder),update(tags,folder,version,updated_at)"),
    ])?;

        let docs = Query::select()
            .column("document_id")
            .from(("private", "filing_outline"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .column("document_id")
                    .from(("private", "filing_evidence"))
                    .take(),
            )
            .take();
        let versions = Query::select()
            .column("version_id")
            .from(("private", "filing_outline"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .column("version_id")
                    .from(("private", "filing_evidence"))
                    .take(),
            )
            .take();
        c.install_built(
            "filing_",
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "filing_outline"))
                    .take(),
            )
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "filing_evidence"))
                    .take(),
            )),
            &[
                (
                    "document",
                    "id",
                    "public.documents",
                    Expr::col("owner_id")
                        .eq(uid())
                        .and(Expr::col("id").in_subquery(docs)),
                    "select,update(id)",
                ),
                (
                    "version",
                    "id",
                    "public.document_versions",
                    Expr::col("id").in_subquery(versions),
                    "select,update(id)",
                ),
            ],
        )?;
        Ok(())
    }
}
mod write_course {
    use crate::commands::{Commands, filtered_member, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn has_scope(relation: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", relation))
                .take(),
        )
    }

    fn key(relation: &'static str, field: &'static str) -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column(field)
                    .from(("private", relation))
                    .take()
                    .into(),
            ),
        )
    }

    fn evidence(outer: [&'static str; 2], inner: [&'static str; 2], scope: Expr) -> Expr {
        Expr::tuple(outer.map(Expr::col)).in_subquery(
            Query::select()
                .columns(inner)
                .from(("private", "filing_evidence"))
                .and_where(scope)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let outline = || key("filing_outline", "run_id");
        c.install_built("filing_", has_scope("filing_outline"), &[
        ("outline_run", "id", "public.course_runs", Expr::col("id").eq(outline()).and(Expr::col("archived_at").is_null()), "select,update(id)"),
        ("outlines", "course_run_id,lecturer_id,version_id,revision,updated_at", "private.course_teaching_outlines", Expr::col("course_run_id").eq(outline()).and(Expr::col("lecturer_id").eq(uid())), "select,insert(course_run_id,lecturer_id,version_id,revision),update(version_id,revision,updated_at)"),
    ])?;

        let org = || key("filing_course", "organisation_id");
        let session = Expr::tuple([Expr::col("id"), Expr::col("course_run_id")]).in_subquery(
            Query::select()
                .columns(["session_key", "id"])
                .from(("private", "filing_course"))
                .take(),
        );
        c.install_built(
            "filing_",
            has_scope("filing_course"),
            &[
                (
                    "identity",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                    "select,update(singleton)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(role)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id")
                        .eq(key("filing_course", "id"))
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "singleton",
                    "private.platform_lms_settings",
                    Expr::col("singleton").and(Expr::col("enabled")),
                    "select,update(singleton)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("id")
                        .eq(org())
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    Expr::col("organisation_id")
                        .eq(org())
                        .and(Expr::col("enabled"))
                        .and(Expr::col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "clients",
                    "organisation_id",
                    "public.client_organisation_memberships",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("organisation_id").eq(org())),
                    "select,update(organisation_id)",
                ),
                (
                    "session",
                    "id",
                    "public.course_sessions",
                    session,
                    "select,update(id)",
                ),
            ],
        )?;

        let internal = || Expr::col("internal");
        let session_version = |scope| {
            evidence(
                ["session_id", "version_id"],
                ["session_id", "version_id"],
                scope,
            )
        };
        let where_actor = || Expr::col("attached_by").eq(uid());
        c.install_built(
        "filing_",
        has_scope("filing_evidence"),
        &[
            (
                "resources",
                "id,run_id,version_id,audience,category,created_by,removed_at",
                "private.course_resources",
                Expr::col("audience").eq("client").and(evidence(
                    ["run_id", "version_id"],
                    ["run_id", "version_id"],
                    internal(),
                )),
                "select,insert(run_id,version_id,audience,category,created_by),update(removed_at)",
            ),
            (
                "attachments",
                "id,session_id,resource_id,version_id,attached_by,source",
                "private.course_attendance_evidence",
                session_version(
                    internal()
                        .or(Expr::col(("course_attendance_evidence", "source")).eq("academy_scan")),
                ),
                "select",
            ),
            (
                "attach_internal",
                "id,session_id,resource_id,version_id,attached_by",
                "private.course_attendance_evidence",
                where_actor()
                    .and(session_version(internal()))
                    .and(filtered_member(
                        "resource_id",
                        "filing_resources",
                        "id",
                        Expr::col("removed_at").is_null(),
                    )),
                "select,insert(session_id,resource_id,version_id,attached_by)",
            ),
            (
                "attach_scan",
                "id,session_id,version_id,attached_by,source",
                "private.course_attendance_evidence",
                where_actor()
                    .and(Expr::col("source").eq("academy_scan"))
                    .and(session_version(internal().not())),
                "select,insert(session_id,version_id,attached_by,source)",
            ),
        ],
    )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("book_documents", visibility::book_documents()),
    built_view!("filing_actor", identity::filing_actor()),
    // Owners may target any active non-self lecturer; admins any non-owner
    // lecturer; management only lecturers without owner/admin/management roles.
    built_view!(
        "filing_certificate_targets",
        identity::filing_certificate_targets()
    ),
    // Installer also excludes the optional website attachment registry.
    built_view!("filing_visible", visibility::filing_visible()),
    built_view!("filing_shared", visibility::filing_shared()),
    built_view!("filing_catalog", catalogue::filing_catalog()),
    built_view!("filing_versions", catalogue::filing_versions()),
    built_view!("filing_delivery", visibility::filing_delivery()),
    built_view!("filing_upload_state", visibility::filing_upload_state()),
    built_view!("filing_search", catalogue::filing_search()),
    built_view!("filing_outline", course::filing_outline()),
    built_view!("filing_course", course::filing_course()),
    // Academy uploads are dedicated evidence and cannot be ordinary course materials.
    built_view!("filing_evidence", filing_evidence()),
];

fn filing_evidence() -> SelectStatement {
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "academy_course_material_intake"), "x")
        .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
        .and_where(Expr::col(("x", "session_id")).equals(("c", "session_key")))
        .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
        .and_where(Expr::col(("x", "purpose")).eq("attendance_evidence"))
        .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
        .and_where(Expr::col(("x", "release_commit")).equals(("c", "installed_release")))
        .take();
    Query::select()
        .expr_as(Expr::col(("c", "id")), "run_id")
        .columns([("c", "internal")])
        .expr_as(Expr::col(("c", "session_key")), "session_id")
        .expr_as(Expr::col(("d", "id")), "document_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .from_as(("private", "filing_course"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(file_receipts::unfenced())
        .and_where(file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("c", "internal"))
                .eq(true)
                .or(Expr::col(("v", "uploaded_by"))
                    .eq(uid())
                    .and(Expr::col(("v", "version")).eq(1))
                    .and(file_receipts::accepted(Expr::col(("c", "edition"))))
                    .and(Expr::exists(intake))),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)?;
    write_course::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn discovery_labels_belong_to_visible_document_and_session_user() {
        let sql = catalogue::filing_search().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#"LEFT JOIN "private"."document_organisation" AS "o""#));
        assert!(sql.contains(r#""o"."document_id" = "d"."id" AND "o"."user_id" = auth.uid()"#));
        assert!(sql.contains(r#"AS "personal_version""#));
    }

    #[test]
    fn evidence_and_activation_keep_their_document_and_organisation_pins() {
        let sql = filing_evidence().to_string(PostgresQueryBuilder);
        for pin in [
            r#""d"."current_version_id" = "v"."id""#,
            r#""x"."session_id" = "c"."session_key""#,
            r#""x"."expected_sha256" = "v"."sha256""#,
            r#""x"."release_commit" = "c"."installed_release""#,
        ] {
            assert!(sql.contains(pin), "{pin} missing from {sql}");
        }
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("filing_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let premium = definition(&sql, "premium");
        assert!(premium.contains(r#"SELECT "organisation_id" FROM "private"."filing_course""#));
        assert!(premium.contains(r#""enabled" AND "activation""#));
    }

    #[test]
    fn historical_contract_and_invoice_versions_protect_the_document() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("filing_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let protected = definition(&sql, "protected");
        assert!(protected.contains("UNION ALL"));
        for field in [
            r#""v"."document_id""#,
            r#""v"."id""#,
            r#""public"."contracts""#,
            r#""public"."invoices""#,
        ] {
            assert!(
                protected.contains(field),
                "{field} missing from {protected}"
            );
        }
        assert!(protected.contains("select id from public.documents"));
        assert!(!protected.contains("current_version_id"));
        assert!(sql.contains("grant select(id) on private.filing_protected to authenticated"));
        assert!(protected.contains("filing_managed"));
    }

    #[test]
    fn certificate_targets_enforce_owner_admin_management_hierarchy() {
        let sql = identity::filing_certificate_targets().to_string(PostgresQueryBuilder);
        for marker in [
            r#""role" = 'owner'"#,
            r#""role" = 'admin'"#,
            r#""role" = 'management'"#,
            r#""u"."role" IN ('lecturer', 'senior_lecturer')"#,
            r#""u"."role" IN ('owner')"#,
            r#""u"."role" IN ('owner', 'admin', 'management')"#,
            "qualifications.verify",
            "users.roles.manage",
            r#""a"."internal""#,
            r#""a"."users""#,
            r#""p"."active""#,
            r#""p"."id" <> "a"."id""#,
        ] {
            assert!(sql.contains(marker), "missing {marker} in {sql}");
        }
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("filing_fixture"))).unwrap();
        let ddl = String::from_utf8(output).unwrap();
        let managed = definition(&ddl, "managed");
        for marker in [
            "select id,original_name,deleted_at from public.documents",
            r#""scope" = 'personal'"#,
            r#""kind" IN ('cv', 'certificate')"#,
            "filing_certificate_targets",
        ] {
            assert!(managed.contains(marker), "missing {marker} in {managed}");
        }
        assert!(
            ddl.contains(
                "grant select,update(original_name,deleted_at) on private.filing_managed to authenticated"
            ),
            "{ddl}"
        );
    }

    fn definition<'a>(sql: &'a str, name: &str) -> &'a str {
        sql.split_once(&format!("create or replace view private.filing_{name} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    }
}
