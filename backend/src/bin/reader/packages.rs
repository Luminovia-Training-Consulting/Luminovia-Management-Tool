//! Package download and import facts never expose scanner receipts or keys.
use super::{Projection, commands::Commands};
use crate::commands::{Definition, filtered_member, member, path, scalar_field, setting, uid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("package_imports", package_imports()),
    built_view!("package_download", package_download()),
    built_view!("package_attachment", package_attachment()),
    built_view!("package_wiki_scope", package_wiki_scope()),
];

fn package_imports() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "package_sha256"),
            ("i", "package_position"),
            ("i", "question_id"),
            ("i", "attribution"),
            ("r", "content"),
        ])
        .from_as(("private", "lms_h5p_question_imports"), "i")
        .join_as(
            InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "organisation_id"))
                .equals(("i", "organisation_id"))
                .and(Expr::col(("a", "staff")))
                .and(Expr::col(("a", "writable"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_bank_question_revisions"),
            "r",
            Expr::col(("r", "question_id"))
                .equals(("i", "question_id"))
                .and(Expr::col(("r", "revision")).eq(1)),
        )
        .and_where(path().is_in([
            "/rpc/course_h5p_collection_import",
            "/rpc/course_h5p_question_import",
        ]))
        .take()
}

fn package_download() -> SelectStatement {
    let published = |table: &'static str, route: &'static str, h5p: bool, standard: Expr| {
        Query::select()
            .column("version_id")
            .expr_as(Expr::val(h5p), "h5p")
            .expr_as(standard, "standard")
            .column("expected_sha256")
            .from(("private", table))
            .and_where(Expr::col("published_at").is_not_null())
            .and_where(Expr::col("withdrawn_at").is_null())
            .and_where(path().eq(route))
            .take()
    };
    let packages = published(
        "materials_h5p",
        "/rpc/course_h5p_download",
        true,
        Expr::col("practice"),
    )
    .union(
        UnionType::All,
        published(
            "materials_scorm",
            "/rpc/course_scorm_download",
            false,
            Expr::col("playback").eq("static"),
        ),
    )
    .take();
    Query::select()
        .column(("a", "edition"))
        .expr_as(Expr::col(("v", "size_bytes")).cast_as("bigint"), "bytes")
        .column(("v", "original_name"))
        .columns([
            ("c", "sha256"),
            ("c", "status"),
            ("c", "mime_type"),
            ("c", "scanner_version"),
            ("c", "document_status"),
            ("c", "kind"),
            ("p", "expected_sha256"),
            ("p", "h5p"),
        ])
        .from_as(("private", "materials_course"), "a")
        .join_as(
            CrossJoin,
            ("private", "materials_clean"),
            "c",
            Expr::val(true),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "id")),
        )
        .join_subquery(
            InnerJoin,
            packages,
            "p",
            Expr::col(("p", "version_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("a", "staff")).or(Expr::col(("a", "learner"))))
        .and_where(Expr::col(("p", "standard")).or(Expr::col(("a", "premium"))))
        .and_where(
            Expr::col(("c", "id"))
                .cast_as("text")
                .eq(setting("luminovia.package_version")),
        )
        .take()
}

fn package_attachment() -> SelectStatement {
    let participant = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "role",
                Expr::col(("role", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("role", "role")).eq("participant")),
            )
            .join_as(
                InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("m", "status")).eq("active"))
                    .and(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "enrol",
                Expr::col(("enrol", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("enrol", "course_run_id")).equals(("a", "id")))
                    .and(Expr::col(("enrol", "status")).is_in(["enrolled", "completed"])),
            )
            .and_where(Expr::col(("p", "id")).equals(("e", "user_id")))
            .and_where(Expr::col(("p", "active")))
            .take(),
    );
    let peer_review = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "lms_peer_matches"), "x")
            .join_as(
                InnerJoin,
                ("private", "lms_peer_entries"),
                "reviewer",
                Expr::col(("reviewer", "id")).equals(("x", "reviewer_entry")),
            )
            .and_where(Expr::col(("x", "author_entry")).equals(("e", "id")))
            .and_where(Expr::col(("x", "run_id")).equals(("e", "run_id")))
            .and_where(Expr::col(("x", "round_number")).equals(("e", "round_number")))
            .and_where(Expr::col(("reviewer", "user_id")).eq(uid()))
            .take(),
    );
    Query::select()
        .column(("a", "edition"))
        .column(("e", "round_number"))
        .expr_as(Expr::col(("v", "size_bytes")).cast_as("bigint"), "bytes")
        .columns([
            ("v", "sha256"),
            ("v", "status"),
            ("v", "mime_type"),
            ("v", "scanner_version"),
        ])
        .expr_as(Expr::col(("d", "status")), "document_status")
        .columns([("d", "kind"), ("u", "expected_sha256")])
        .from_as(("private", "assessment_course"), "a")
        .join_as(
            InnerJoin,
            ("private", "lms_peer_entries"),
            "e",
            Expr::col(("e", "run_id")).equals(("a", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "lms_peer_rounds"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("e", "run_id"))
                .and(Expr::col(("r", "round_number")).equals(("e", "round_number"))),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_portfolio_uploads"),
            "u",
            Expr::col(("u", "version_id")).equals(("e", "attachment_version")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("u", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).equals(("e", "user_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "owner_id")).equals(("e", "user_id")))
                .and(Expr::col(("d", "unfenced")))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(path().eq("/rpc/course_peer_feedback_attachment"))
        .and_where(
            Expr::col(("v", "id"))
                .cast_as("text")
                .eq(setting("luminovia.package_version")),
        )
        .and_where(participant)
        .and_where(
            Expr::col(("a", "staff")).or(Expr::col(("a", "learner")).and(
                Expr::col(("e", "user_id"))
                    .eq(uid())
                    .or(Expr::col(("r", "stage"))
                        .eq("reviewing")
                        .and(Expr::col(("e", "approved")))
                        .and(peer_review)),
            )),
        )
        .take()
}

fn package_wiki_scope() -> SelectStatement {
    let client = crate::reader_scope::role("client");
    let teaching_run = || {
        Expr::col(("r", "template_id"))
            .equals(("t", "id"))
            .and(
                Expr::col(("t", "owner_organisation_id"))
                    .is_null()
                    .or(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id"))),
            )
            .and(crate::reader_scope::teaching_role())
    };
    let company_run = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(Expr::col(("r", "organisation_id")).is_not_null())
            .take(),
    );
    let owned = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_lms_clients"))
            .and_where(Expr::col("organisation_id").equals(("t", "owner_organisation_id")))
            .take(),
    );
    let exclusive_client = Expr::col(("t", "owner_organisation_id"))
        .is_null()
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_lms_clients"), "c")
                .and_where(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("public", "course_runs"), "r")
                        .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                        .and_where(
                            Expr::col(("r", "organisation_id")).equals(("c", "organisation_id")),
                        )
                        .take(),
                ))
                .and_where(
                    Expr::exists(
                        Query::select()
                            .expr(1)
                            .from_as(("public", "course_runs"), "r")
                            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                            .and_where(crate::commands::distinct(
                                Expr::col(("r", "organisation_id")),
                                Expr::col(("c", "organisation_id")),
                            ))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        ));
    let current_teacher = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "claim",
                Expr::col(("claim", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("claim", "lecturer_id")).equals(("a", "id")))
                    .and(Expr::col(("claim", "status")).eq("confirmed")),
            )
            .and_where(teaching_run())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "reader_company_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not(),
            )
            .take(),
    );
    let learner = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("private", "learning_file_context"),
                "f",
                Expr::col(("f", "id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("f", "learner")))
                    .and(Expr::col(("f", "premium"))),
            )
            .and_where(teaching_run())
            .take(),
    );
    Query::select()
        .column(("t", "owner_organisation_id"))
        .column(("a", "courses"))
        .expr_as(client, "client")
        .expr_as(
            Expr::col(("t", "building_block_id")).is_not_null(),
            "building_block",
        )
        .expr_as(company_run, "company_run")
        .expr_as(owned, "owned")
        .expr_as(exclusive_client, "exclusive_client")
        .expr_as(current_teacher, "current_teacher")
        .expr_as(learner, "learner")
        .from_as(("public", "course_templates"), "t")
        .join_as(
            CrossJoin,
            ("private", "knowledge_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "staff")))
        .and_where(path().eq("/rpc/manage_wiki_course_template"))
        .and_where(
            Expr::col(("t", "id"))
                .cast_as("text")
                .eq(setting("luminovia.wiki_template")),
        )
        .take()
}

fn active_own_profile() -> Expr {
    Expr::col("id").eq(uid()).and(Expr::col("active"))
}

fn has_academy_profile() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "package_academy_profile"))
            .take(),
    )
}

fn install_h5p_imports(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let imports = [
        "/rpc/course_h5p_question_import",
        "/rpc/course_h5p_collection_import",
    ];
    let assessment_staff = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "assessment_course"))
            .and_where(Expr::col("staff"))
            .and_where(Expr::col("writable"))
            .take(),
    );
    let definitions: [Definition<Expr>; 3] = [
        (
            "heads",
            "id,organisation_id,author_id,revision",
            "private.course_bank_questions",
            Expr::col("author_id")
                .eq(uid())
                .and(Expr::col("revision").eq(1))
                .and(member(
                    "organisation_id",
                    "assessment_course",
                    "organisation_id",
                )),
            "select,insert",
        ),
        (
            "revisions",
            "question_id,revision,content,topic,difficulty,archived,created_by",
            "private.course_bank_question_revisions",
            Expr::col("created_by")
                .eq(uid())
                .and(Expr::col("revision").eq(1))
                .and(Expr::col("archived").eq(false))
                .and(Expr::col("difficulty").eq("introductory"))
                .and(member("question_id", "package_write_heads", "id")),
            "insert",
        ),
        (
            "imports",
            "organisation_id,package_sha256,package_position,question_id,attribution,imported_by",
            "private.lms_h5p_question_imports",
            Expr::col("imported_by")
                .eq(uid())
                .and(member(
                    "organisation_id",
                    "assessment_course",
                    "organisation_id",
                ))
                .and(member("question_id", "package_write_heads", "id")),
            "insert",
        ),
    ];
    c.install_built(
        "package_write_",
        path().is_in(imports).and(assessment_staff),
        &definitions,
    )
}

fn install_xapi_status(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let xapi_status: [Definition<Expr>; 1] = [(
        "status",
        "run_id,through,reported_at,submitted,retries,failure",
        "private.course_xapi_delivery_status",
        filtered_member(
            "run_id",
            "assessment_course",
            "id",
            Expr::col("writable").and(Expr::col("manager")),
        ),
        "select,insert,update(through,reported_at,submitted,retries,failure)",
    )];
    c.install_built(
        "package_write_",
        path().eq("/rpc/report_course_xapi_delivery"),
        &xapi_status,
    )
}

fn install_academy_base(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let academy_active = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").ne("internal"))
            .and_where(
                Expr::col("starts_at")
                    .lte(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
            )
            .and_where(
                Expr::col("expires_at")
                    .gt(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
            )
            .and_where(Expr::col("licensed_release").equals("installed_release"))
            .take(),
    );
    let academy_definitions: [Definition<Expr>; 3] = [
        (
            "installation",
            "singleton",
            "private.installation_identity",
            Expr::col("singleton"),
            "select,update(singleton)",
        ),
        (
            "profile",
            "id",
            "public.profiles",
            active_own_profile(),
            "select,update(id)",
        ),
        (
            "roles",
            "role,user_id",
            "public.user_roles",
            Expr::col("user_id").eq(uid()),
            "select,update(user_id)",
        ),
    ];
    c.install_built(
        "package_academy_",
        path()
            .is_in([
                "/rpc/academy_create_course_draft",
                "/rpc/academy_learning_action",
            ])
            .and(academy_active),
        &academy_definitions,
    )
}

fn install_academy_draft(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let draft_request = has_academy_profile().and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "editor_actor"))
            .and_where(Expr::col("manager"))
            .take(),
    ));
    let draft_definitions: [Definition<Expr>; 2] = [
        (
            "drafts",
            "actor_id,request_id,request_digest,run_id",
            "private.academy_course_draft_requests",
            Expr::col("actor_id").eq(uid()),
            "select,insert",
        ),
        (
            "companies",
            "id",
            "public.organisations",
            Expr::col("archived_at").is_null(),
            "select,update(id)",
        ),
    ];
    c.install_built(
        "package_academy_",
        path()
            .eq("/rpc/academy_create_course_draft")
            .and(draft_request),
        &draft_definitions,
    )
}

fn install_academy_learning(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let learning_definitions: [Definition<Expr>; 3] = [
        (
            "members",
            "user_id",
            "private.company_participant_memberships",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("status").eq("active"))
                .and(member("organisation_id", "ws_writer", "organisation_id")),
            "select,update(user_id)",
        ),
        (
            "enrolled",
            "user_id",
            "public.course_enrolments",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("status").is_in(["enrolled", "completed"]))
                .and(filtered_member(
                    "course_run_id",
                    "ws_writer",
                    "id",
                    Expr::col("learner"),
                )),
            "select,update(user_id)",
        ),
        (
            "preparation",
            "actor_id,request_id,course_id,item_id,digest",
            "private.academy_preparation_requests",
            Expr::col("actor_id").eq(uid()).and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "ws_writer"))
                    .and_where(Expr::col("manager"))
                    .and_where(Expr::col("operation").eq("preparation_create"))
                    .take(),
            )),
            "select,insert",
        ),
    ];
    c.install_built(
        "package_academy_",
        path()
            .eq("/rpc/academy_learning_action")
            .and(has_academy_profile()),
        &learning_definitions,
    )
}

fn install_wiki_links(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let wiki_scope = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "knowledge_actor"))
            .and_where(Expr::col("staff"))
            .take(),
    );
    let wiki_definitions: [Definition<Expr>; 7] = [
        (
            "profile",
            "id",
            "public.profiles",
            active_own_profile(),
            "select,update(id)",
        ),
        (
            "roles",
            "user_id",
            "public.user_roles",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("role").eq("client")),
            "select,update(user_id)",
        ),
        (
            "members",
            "organisation_id",
            "public.client_organisation_memberships",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("removed_at").is_null()),
            "select,update(organisation_id)",
        ),
        (
            "companies",
            "id",
            "public.organisations",
            Expr::col("archived_at").is_null().and(member(
                "id",
                "dashboard_memberships",
                "organisation_id",
            )),
            "select,update(id)",
        ),
        (
            "pages",
            "id,current_version,published_version",
            "public.wiki_pages",
            Expr::col("archived")
                .eq(false)
                .and(
                    Expr::col("id")
                        .cast_as("text")
                        .eq(setting("luminovia.wiki_target")),
                )
                .and(
                    Expr::col("owner_id")
                        .eq(uid())
                        .or(scalar_field("knowledge_actor", "wiki")),
                ),
            "select,update(id)",
        ),
        (
            "templates",
            "id,archived_at",
            "public.course_templates",
            Expr::col("id")
                .cast_as("text")
                .eq(setting("luminovia.wiki_template")),
            "select,update(id)",
        ),
        (
            "links",
            "page_id,revision,template_id",
            "private.wiki_revision_course_templates",
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "package_wiki_pages"), "p")
                    .and_where(
                        Expr::col(("p", "id"))
                            .equals(("wiki_revision_course_templates", "page_id")),
                    )
                    .and_where(
                        Expr::col(("p", "current_version"))
                            .equals(("wiki_revision_course_templates", "revision")),
                    )
                    .and_where(crate::commands::distinct(
                        Expr::col(("p", "published_version")),
                        Expr::col(("p", "current_version")),
                    ))
                    .take(),
            ),
            "select,insert,delete",
        ),
    ];
    c.install_built(
        "package_wiki_",
        path()
            .eq("/rpc/manage_wiki_course_template")
            .and(wiki_scope),
        &wiki_definitions,
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    for install in [
        install_h5p_imports,
        install_xapi_status,
        install_academy_base,
        install_academy_draft,
        install_academy_learning,
        install_wiki_links,
    ] {
        install(c)?;
    }
    Ok(())
}

#[test]
fn package_views_and_writes_keep_publication_and_scoped_access() {
    use sea_query::PostgresQueryBuilder;
    let imports = package_imports().to_string(PostgresQueryBuilder);
    let downloads = package_download().to_string(PostgresQueryBuilder);
    let attachment = package_attachment().to_string(PostgresQueryBuilder);
    let wiki = package_wiki_scope().to_string(PostgresQueryBuilder);
    assert!(imports.contains("course_h5p_question_import"));
    assert!(downloads.contains("materials_h5p"));
    assert!(downloads.contains("materials_scorm"));
    assert!(downloads.contains("luminovia.package_version"));
    assert!(attachment.contains("lms_peer_matches"));
    assert!(attachment.contains("AS \"document_status\""));
    assert!(attachment.contains("company_participant_memberships"));
    assert!(attachment.contains("reviewing"));
    assert!(wiki.contains("exclusive_client"));
    assert!(wiki.contains("reader_company_blocks"));
    assert!(wiki.contains("learning_file_context"));

    let mut output = Vec::new();
    let mut access = Commands::new(&mut output, Some("package_writer_fixture"));
    commands(&mut access).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("package_write_heads"));
    assert!(sql.contains("academy_learning_action"));
    assert!(sql.contains("package_wiki_links"));
    assert!(sql.contains("select,insert,delete"));
}
