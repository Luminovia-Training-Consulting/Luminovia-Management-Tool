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
                    .in_subquery(visible)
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
