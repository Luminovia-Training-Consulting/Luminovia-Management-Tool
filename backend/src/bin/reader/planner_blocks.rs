//! Keep imported package metadata, internal notes and commercial terms private to dual managers.
use super::{Projection, commands::Commands};
mod facts {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn block_slots() -> SelectStatement {
        let jobs = Query::select()
            .column("job_id")
            .from(("private", "block_jobs"))
            .take();
        let offers = Query::select()
            .column("job_id")
            .from(("private", "block_offers"))
            .take();
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "job_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .from_as(("public", "job_sessions"), "s")
            .and_where(
                Expr::col(("s", "job_id"))
                    .in_subquery(jobs)
                    .or(Expr::col(("s", "job_id")).in_subquery(offers)),
            )
            .take()
    }

    pub(super) fn block_internal_links() -> SelectStatement {
        Query::select()
            .columns([
                ("l", "organisation_id"),
                ("l", "source_key"),
                ("l", "external_id"),
                ("l", "sha256"),
                ("v", "document_id"),
                ("l", "document_version_id"),
            ])
            .from_as(("private", "training_block_internal_documents"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("l", "document_version_id")),
            )
            .and_where(Expr::from(
                Query::select()
                    .column("manager")
                    .from(("private", "block_actor"))
                    .take(),
            ))
            .take()
    }

    pub(super) fn block_links() -> SelectStatement {
        let claim = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("l", "job_id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take();
        Query::select()
            .columns([
                ("l", "job_id"),
                ("l", "sha256"),
                ("v", "document_id"),
                ("l", "document_version_id"),
                ("l", "release_to_lecturers"),
            ])
            .expr_as(Expr::col(("v", "original_name")), "name")
            .from_as(("private", "training_block_document_links"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("l", "document_version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "block_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))
                    .and(
                        Expr::col(("l", "job_id")).in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "reader_visible_jobs"))
                                .take(),
                        ),
                    )
                    .and(Expr::col(("l", "release_to_lecturers")))
                    .and(Expr::col(("v", "sha256")).equals(("l", "sha256")))
                    .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                    .and(Expr::col(("v", "status")).eq("clean"))
                    .and(Expr::col(("d", "status")).eq("clean"))
                    .and(Expr::col(("d", "scope")).eq("personal"))
                    .and(Expr::col(("d", "kind")).eq("material"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::exists(claim))),
            )
            .take()
    }

    pub(super) fn block_answers() -> SelectStatement {
        Query::select()
            .columns([("x", "job_id"), ("x", "lecturer_id")])
            .expr_as(Expr::col(("p", "display_name")), "name")
            .columns([("x", "response"), ("x", "changed_at")])
            .from_as(("private", "training_block_responses"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("x", "lecturer_id")),
            )
            .and_where(Expr::from(
                Query::select()
                    .column("manager")
                    .from(("private", "block_actor"))
                    .take(),
            ))
            .take()
    }
}
mod native {
    use crate::commands::scalar_field;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn block_native() -> SelectStatement {
        let course = Query::select()
            .columns([("x", "starts_at"), ("x", "ends_at")])
            .from_as(("public", "course_sessions"), "x")
            .and_where(Expr::col(("j", "id")).is_null())
            .and_where(Expr::col(("x", "course_run_id")).equals(("r", "id")))
            .take();
        let slots = Query::select()
            .columns([("s", "starts_at"), ("s", "ends_at")])
            .from_as(("public", "job_sessions"), "s")
            .and_where(Expr::col(("s", "job_id")).equals(("j", "id")))
            .union(UnionType::All, course)
            .take();
        let imported = Query::select()
            .expr(1)
            .from_as(("private", "training_block_imports"), "b")
            .and_where(Expr::col(("b", "course_run_id")).equals(("r", "id")))
            .take();
        Query::select()
            .column(("r", "organisation_id"))
            .expr_as(Expr::col(("r", "id")), "run_id")
            .expr_as(Expr::col(("j", "id")), "job_id")
            .column(("t", "title"))
            .expr_as(Expr::col(("j", "title")), "job_title")
            .columns([("slot", "starts_at"), ("slot", "ends_at")])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_lateral(JoinType::InnerJoin, slots, "slot", Expr::val(true))
            .and_where(scalar_field("block_actor", "manager"))
            .and_where(Expr::exists(imported).not())
            .take()
    }
}
mod scope {
    use crate::commands::{scalar_field, setting_uuid};
    use crate::reader_scope::grant;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn manager() -> Expr {
        scalar_field("block_actor", "manager")
    }
    pub(super) fn block_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("a", "teacher")])
            .expr_as(
                Expr::col(("a", "manager")).and(grant("courses.manage")),
                "manager",
            )
            .expr_as(setting_uuid("luminovia.block_id"), "target")
            .from_as(("private", "market_actor"), "a")
            .take()
    }
    pub(super) fn block_companies() -> SelectStatement {
        Query::select()
            .column("id")
            .from(("public", "organisations"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(manager())
            .take()
    }
    pub(super) fn block_originals() -> SelectStatement {
        Query::select()
            .columns([
                ("b", "job_id"),
                ("b", "course_run_id"),
                ("b", "organisation_id"),
                ("b", "source_key"),
                ("b", "external_id"),
                ("b", "module_key"),
                ("b", "source_version"),
                ("b", "source"),
                ("b", "reviewed"),
                ("b", "provisional"),
            ])
            .from_as(("private", "training_block_imports"), "b")
            .and_where(manager())
            .take()
    }
    pub(super) fn block_schedule() -> SelectStatement {
        Query::select()
            .columns(["organisation_id", "source_key", "external_id", "source"])
            .from(("private", "training_block_internal_schedule"))
            .and_where(manager())
            .take()
    }
    pub(super) fn block_offers() -> SelectStatement {
        Query::select()
            .columns([("b", "job_id")])
            .expr_as(
                Expr::col(("b", "reviewed")).binary(PgBinOper::CastJsonField, "code"),
                "code",
            )
            .expr_as(
                Expr::col(("b", "source")).binary(PgBinOper::CastJsonField, "department"),
                "department",
            )
            .columns([("j", "status"), ("b", "provisional")])
            .from_as(("private", "training_block_imports"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("b", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_visible_jobs"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "block_actor"))
                    .take(),
            ))
            .take()
    }
    pub(super) fn block_jobs() -> SelectStatement {
        let visible = Query::select()
            .column("id")
            .from(("private", "reader_visible_jobs"))
            .take();
        let confirmed = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take();
        Query::select()
            .columns([
                ("b", "job_id"),
                ("b", "version"),
                ("j", "status"),
                ("j", "title"),
            ])
            .expr_as(
                Expr::col(("b", "reviewed")).binary(PgBinOper::CastJsonField, "code"),
                "code",
            )
            .expr_as(
                Expr::col(("b", "source")).binary(PgBinOper::CastJsonField, "department"),
                "department",
            )
            .columns([
                ("j", "description"),
                ("j", "terms"),
                ("b", "provisional"),
                ("j", "total_amount"),
                ("j", "currency"),
                ("j", "rate_unit"),
            ])
            .column(("r", "response"))
            .columns([("j", "delivery_type"), ("j", "location")])
            .from_as(("private", "training_block_imports"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("b", "job_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "block_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_block_responses"),
                "r",
                Expr::col(("r", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("r", "lecturer_id")).equals(("a", "id"))),
            )
            .and_where(
                Expr::col(("a", "manager"))
                    .eq(true)
                    .or(Expr::col(("a", "teacher"))
                        .eq(true)
                        .and(Expr::col(("j", "id")).in_subquery(visible))
                        .and(
                            Expr::col(("j", "status"))
                                .is_in(["published", "filled"])
                                .or(Expr::exists(confirmed)),
                        )),
            )
            .take()
    }
}
#[path = "planner_blocks/windows.rs"]
mod windows;
mod write {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    fn target() -> Expr {
        scalar_field("block_actor", "target")
    }
    fn document_link(relation: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", relation), "l")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id"))
                        .equals(("l", "document_version_id"))
                        .and(Expr::col(("l", "sha256")).equals(("v", "sha256"))),
                )
                .and_where(
                    Expr::col(("l", "document_version_id"))
                        .equals(("documents", "current_version_id")),
                )
                .take(),
        )
    }
    const MANAGER_AUDIT_ACTIONS: [&str; 5] = [
        "training_block.imported",
        "training_block.review",
        "training_block.publish",
        "training_block.withdraw",
        "training_block.assignment_confirmed",
    ];

    fn is_manager() -> Expr {
        scalar_field("block_actor", "manager")
    }

    fn target_eq(col: &'static str) -> Expr {
        Expr::col(col).eq(target())
    }

    fn install_log(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_log_",
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "block_actor"))
                    .take(),
            ),
            &[(
                "events",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid()).and(
                    Expr::col("action")
                        .is_in(["training_block.interested", "training_block.reserved"])
                        .and(path().eq("/rpc/respond_to_training_block"))
                        .and(member("resource_id", "block_jobs", "job_id"))
                        .or(is_manager().and(
                            Expr::col("action")
                                .eq("training_block.internal_documents")
                                .and(target_eq("resource_id"))
                                .or(Expr::col("action").is_in(MANAGER_AUDIT_ACTIONS).and(member(
                                    "resource_id",
                                    "block_originals",
                                    "job_id",
                                ))),
                        )),
                ),
                "insert",
            )],
        )
    }

    fn install_respond(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_respond_",
            path()
                .eq("/rpc/respond_to_training_block")
                .and(scalar_field("block_actor", "teacher")),
            &[
                (
                    "job",
                    "id",
                    "public.jobs",
                    target_eq("id").and(member("id", "reader_visible_jobs", "id")),
                    "select,update(id)",
                ),
                (
                    "answers",
                    "job_id,lecturer_id,response,changed_at",
                    "private.training_block_responses",
                    Expr::col("lecturer_id").eq(uid()).and(
                        member("job_id", "block_respond_job", "id")
                            .and(Expr::col("response").is_in(["interested", "reserved"])),
                    ),
                    "select,insert(job_id,lecturer_id,response),update(response,changed_at)",
                ),
            ],
        )
    }

    fn install_assign(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_assign_",
            path()
                .eq("/rpc/confirm_training_block_assignment")
                .and(is_manager()),
            &[
                (
                    "job",
                    "id,terms_version,lifecycle_version",
                    "public.jobs",
                    target_eq("id"),
                    "select,update(id)",
                ),
                (
                    "import",
                    "job_id,version",
                    "private.training_block_imports",
                    target_eq("job_id"),
                    "select,update(version)",
                ),
                (
                    "approvals",
                    "job_id,lecturer_id,request_id,approved_by,reason",
                    "private.training_block_assignment_approvals",
                    target_eq("job_id").and(
                        Expr::col("lecturer_id").eq(scalar_field("allocation_scope", "teacher")),
                    ),
                    "select,insert,delete",
                ),
            ],
        )
    }

    fn install_file(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_file_",
            path()
                .is_in([
                    "/rpc/review_training_block",
                    "/rpc/bind_training_block_internal_documents",
                ])
                .and(is_manager()),
            &[
                (
                    "docs",
                    "id,current_version_id",
                    "public.documents",
                    Expr::col("deleted_at")
                        .is_null()
                        .and(Expr::col("scope").eq("personal"))
                        .and(Expr::col("kind").eq("material"))
                        .and(Expr::col("status").eq("clean"))
                        .and(
                            Expr::col("owner_id")
                                .eq(uid())
                                .or(document_link("block_links"))
                                .or(document_link("block_internal_links")),
                        ),
                    "select,update(id)",
                ),
                (
                    "versions",
                    "id,document_id,sha256,size_bytes",
                    "public.document_versions",
                    Expr::col("mime_type").eq("application/pdf").and(
                        Expr::col("status").eq("clean").and(member(
                            "id",
                            "block_file_docs",
                            "current_version_id",
                        )),
                    ),
                    "select,update(id)",
                ),
            ],
        )
    }

    fn install_bind(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_bind_",
            path()
                .eq("/rpc/bind_training_block_internal_documents")
                .and(is_manager()),
            &[
                (
                    "plan",
                    "organisation_id,source_key,external_id,source",
                    "private.training_block_internal_schedule",
                    target_eq("organisation_id"),
                    "select,update(external_id)",
                ),
                (
                    "links",
                    "organisation_id,source_key,external_id,sha256,document_version_id",
                    "private.training_block_internal_documents",
                    target_eq("organisation_id").and(member(
                        "document_version_id",
                        "block_file_versions",
                        "id",
                    )),
                    "select,insert,update(document_version_id)",
                ),
            ],
        )
    }

    fn install_edit(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_edit_",
            path().eq("/rpc/review_training_block").and(is_manager()),
            &[
                (
                    "jobs",
                    "id,title,description,terms,amount,total_amount,delivery_type,location,\
                status,lifecycle_version,terms_version,capacity",
                    "public.jobs",
                    target_eq("id").and(member("id", "block_originals", "job_id")),
                    "select,update(capacity,title,description,terms,amount,total_amount,\
                delivery_type,location,terms_version)",
                ),
                (
                    "imports",
                    "job_id,reviewed,provisional,version,source,authorized_publication",
                    "private.training_block_imports",
                    target_eq("job_id"),
                    "select,update(reviewed,provisional,version,authorized_publication)",
                ),
                (
                    "runs",
                    "id,template_id,delivery_type,venue",
                    "public.course_runs",
                    Expr::col("id").in_subquery(
                        Query::select()
                            .column("course_run_id")
                            .from(("private", "block_originals"))
                            .and_where(target_eq("job_id"))
                            .take(),
                    ),
                    "select,update(delivery_type,venue)",
                ),
                (
                    "templates",
                    "id,title,description",
                    "public.course_templates",
                    member("id", "block_edit_runs", "template_id"),
                    "select,update(title,description)",
                ),
                (
                    "links",
                    "job_id,sha256,document_version_id,release_to_lecturers",
                    "private.training_block_document_links",
                    target_eq("job_id").and(member(
                        "document_version_id",
                        "block_file_versions",
                        "id",
                    )),
                    "select,insert,update(document_version_id,release_to_lecturers)",
                ),
            ],
        )
    }

    fn install_load(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "block_load_",
            path().eq("/rpc/import_training_blocks").and(is_manager()),
            &[
                (
                    "company",
                    "id",
                    "public.organisations",
                    target_eq("id").and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "templates",
                    "id,title,owner_organisation_id",
                    "public.course_templates",
                    member("owner_organisation_id", "block_load_company", "id"),
                    "select(id),insert(title,owner_organisation_id)",
                ),
                (
                    "runs",
                    "id,template_id,organisation_id,time_zone,creation_origin",
                    "public.course_runs",
                    member("organisation_id", "block_load_company", "id").and(
                        member("template_id", "block_load_templates", "id").and(
                            Expr::col("creation_origin")
                                .eq("staff")
                                .and(Expr::col("time_zone").eq("Europe/Berlin")),
                        ),
                    ),
                    "select(id),insert(template_id,organisation_id,time_zone,creation_origin)",
                ),
                (
                    "times",
                    "id,course_run_id,starts_at,ends_at",
                    "public.course_sessions",
                    member("course_run_id", "block_load_runs", "id"),
                    "select,insert(course_run_id,starts_at,ends_at)",
                ),
                (
                    "jobs",
                    "id,course_run_id,title,description,customer_name,delivery_type,\
                time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,\
                created_by",
                    "public.jobs",
                    Expr::col("created_by").eq(uid()).and(
                        Expr::col("status")
                            .eq("draft")
                            .and(Expr::col("amount").eq(0).and(
                                Expr::col("total_amount").eq(0).and(
                                    Expr::col("requires_contract").and(member(
                                        "course_run_id",
                                        "block_load_runs",
                                        "id",
                                    )),
                                ),
                            )),
                    ),
                    "select(id),insert(course_run_id,title,description,customer_name,\
                delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,\
                terms,requires_contract,created_by)",
                ),
                (
                    "slots",
                    "job_id,course_session_id,starts_at,ends_at",
                    "public.job_sessions",
                    member("job_id", "block_load_jobs", "id").and(member(
                        "course_session_id",
                        "block_load_times",
                        "id",
                    )),
                    "insert",
                ),
                (
                    "imports",
                    "job_id,course_run_id,organisation_id,source_key,source_version,\
                external_id,module_key,source,provisional",
                    "private.training_block_imports",
                    target_eq("organisation_id").and(
                        member("job_id", "block_load_jobs", "id").and(member(
                            "course_run_id",
                            "block_load_runs",
                            "id",
                        )),
                    ),
                    "insert",
                ),
                (
                    "schedule",
                    "organisation_id,source_key,external_id,source_version,source",
                    "private.training_block_internal_schedule",
                    target_eq("organisation_id"),
                    "insert",
                ),
            ],
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        for install in [
            install_log,
            install_respond,
            install_assign,
            install_file,
            install_bind,
            install_edit,
            install_load,
        ] {
            install(c)?;
        }
        Ok(())
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("block_actor", scope::block_actor()),
    built_view!("block_companies", scope::block_companies()),
    built_view!("block_originals", scope::block_originals()),
    built_view!("block_schedule", scope::block_schedule()),
    built_view!("block_native", native::block_native()),
    built_view!("block_offers", scope::block_offers()),
    built_view!("block_jobs", scope::block_jobs()),
    built_view!("block_slots", facts::block_slots()),
    built_view!("block_internal_links", facts::block_internal_links()),
    built_view!("block_links", facts::block_links()),
    built_view!("block_answers", facts::block_answers()),
    built_view!("block_offer_facts", windows::block_offer_facts()),
    // Older readers still expect the computed column during a rolling update.
    built_view!("block_offer_slots", windows::block_offer_slots()),
    built_view!("block_prior_windows", windows::block_prior_windows()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn training_block_documents_keep_claim_and_version_fences() {
    use sea_query::PostgresQueryBuilder;
    let links = facts::block_links().to_string(PostgresQueryBuilder);
    assert!(links.contains(r#""d"."current_version_id" = "v"."id""#));
    assert!(links.contains(r#""c"."lecturer_id" = "a"."id""#));
    assert!(links.contains(r#""v"."sha256" = "l"."sha256""#));
    let native = native::block_native().to_string(PostgresQueryBuilder);
    assert!(native.contains(" UNION ALL "));
    assert!(native.contains(r#""j"."id" IS NULL"#));
}
