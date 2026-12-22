//! Draft and published revisions can diverge. Every dependent lookup starts
//! at the same reader-visible page version, including attachment downloads.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

mod files {
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    fn eligible_version() -> Expr {
        c("v", "status")
            .eq("clean")
            .and(c("v", "sha256").is_not_null())
    }

    fn eligible_document() -> Expr {
        c("d", "id")
            .equals(("v", "document_id"))
            .and(c("d", "unfenced"))
            .and(c("d", "deleted_at").is_null())
            .and(c("d", "status").eq("clean"))
            .and(c("d", "scope").eq("personal"))
            .and(c("d", "kind").eq("material"))
    }

    pub(super) fn wiki_reader_attachments() -> SelectStatement {
        Query::select()
            .columns([("x", "id"), ("x", "version_id")])
            .expr_as(c("v", "original_name"), "name")
            .columns([("v", "mime_type"), ("v", "sha256")])
            .from_as(("private", "wiki_reader_pages"), "p")
            .join_as(
                InnerJoin,
                ("private", "wiki_revision_attachments"),
                "x",
                c("x", "page_id")
                    .equals(("p", "id"))
                    .and(c("x", "revision").equals(("p", "version"))),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "id")
                    .equals(("x", "version_id"))
                    .and(eligible_version()),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                eligible_document(),
            )
            .and_where(
                c("p", "route")
                    .eq("/rpc/wiki_attachments")
                    .or(c("p", "route")
                        .eq("/rpc/wiki_attachment_access")
                        .and(c("x", "id").equals(("p", "link_key")))),
            )
            .take()
    }

    pub(super) fn wiki_author_file() -> SelectStatement {
        Query::select()
            .column(("d", "id"))
            .expr_as(c("v", "id"), "version_id")
            .from_as(("private", "wiki_reader_actor"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "id")
                    .equals(("a", "version_key"))
                    .and(eligible_version()),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                eligible_document().and(c("d", "owner_id").equals(("a", "id"))),
            )
            .and_where(c("a", "route").eq("/rpc/manage_wiki_attachment"))
            .take()
    }

    #[test]
    fn attachments_and_author_files_share_clean_version_and_document_checks() {
        let reader = wiki_reader_attachments().to_string(sea_query::PostgresQueryBuilder);
        let author = wiki_author_file().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "unfenced",
            "deleted_at",
            "'material'",
            "'personal'",
            "sha256",
        ] {
            assert!(
                reader.contains(marker) && author.contains(marker),
                "{marker}"
            );
        }
        assert!(reader.contains(r#""x"."revision" = "p"."version""#));
        assert!(reader.contains(r#""x"."id" = "p"."link_key""#));
        assert!(author.contains(r#""d"."owner_id" = "a"."id""#));
    }
}
mod read {
    //! Typed wiki reader actor, page, and revision projections.
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn current_version() -> Expr {
        Expr::case(
            Expr::col(("p", "owner_id"))
                .equals(("a", "id"))
                .or(Expr::col(("a", "wiki"))),
            Expr::col(("p", "current_version")),
        )
        .finally(Expr::col(("p", "published_version")))
        .into()
    }

    pub(super) fn wiki_reader_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("a", "courses"), ("a", "wiki")])
            .expr_as(path(), "route")
            .expr_as(setting_uuid("luminovia.wiki_target"), "page_key")
            .expr_as(setting_uuid("luminovia.wiki_company"), "org_key")
            .expr_as(setting_uuid("luminovia.wiki_version"), "version_key")
            .expr_as(setting_uuid("luminovia.wiki_link"), "link_key")
            .from_as(("private", "knowledge_actor"), "a")
            .and_where(Expr::col(("a", "staff")))
            .and_where(path().is_in([
                "/rpc/wiki_pages_list",
                "/rpc/wiki_page",
                "/rpc/wiki_page_history",
                "/rpc/wiki_attachments",
                "/rpc/wiki_attachment_access",
                "/rpc/wiki_course_templates",
                "/rpc/wiki_course_template_choices",
                "/rpc/save_wiki_page",
                "/rpc/manage_wiki_attachment",
            ]))
            .take()
    }

    pub(super) fn wiki_reader_pages() -> SelectStatement {
        let owner_or_wiki = Expr::col(("p", "owner_id"))
            .equals(("a", "id"))
            .or(Expr::col(("a", "wiki")));
        let attachment_link = Expr::exists(
            one("private", "wiki_revision_attachments", "x")
                .and_where(Expr::col(("x", "id")).equals(("a", "link_key")))
                .and_where(Expr::col(("x", "page_id")).equals(("p", "id")))
                .and_where(Expr::col(("x", "revision")).eq(current_version()))
                .take(),
        );
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "owner_id"),
                ("p", "archived"),
                ("p", "updated_at"),
                ("p", "published_version"),
            ])
            .expr_as(current_version(), "version")
            .expr_as(owner_or_wiki.clone(), "editor")
            .columns([("a", "route"), ("a", "org_key"), ("a", "link_key")])
            .from_as(("public", "wiki_pages"), "p")
            .join_as(
                JoinType::CrossJoin,
                ("private", "wiki_reader_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                owner_or_wiki.or(Expr::col(("p", "archived"))
                    .not()
                    .and(Expr::col(("p", "published_version")).is_not_null())),
            )
            .and_where(
                Expr::col(("a", "route"))
                    .eq("/rpc/wiki_pages_list")
                    .or(Expr::col(("p", "id")).equals(("a", "page_key")))
                    .or(Expr::col(("a", "route"))
                        .eq("/rpc/wiki_attachment_access")
                        .and(attachment_link)),
            )
            .take()
    }

    pub(super) fn wiki_reader_current() -> SelectStatement {
        let content = Expr::case(
            Expr::col(("p", "route")).eq("/rpc/wiki_page"),
            Expr::col(("r", "content")),
        );
        Query::select()
            .columns([
                ("p", "id"),
                ("r", "title"),
                ("r", "locale"),
                ("r", "category_id"),
            ])
            .expr_as(Expr::col(("c", "label_de")), "category_label_de")
            .expr_as(Expr::col(("c", "label_en")), "category_label_en")
            .columns([("p", "owner_id")])
            .expr_as(Expr::col(("u", "display_name")), "owner_name")
            .columns([
                ("p", "archived"),
                ("p", "editor"),
                ("p", "version"),
                ("p", "published_version"),
                ("p", "updated_at"),
                ("r", "content_text"),
            ])
            .expr_as(content, "content")
            .from_as(("private", "wiki_reader_pages"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "wiki_revisions"),
                "r",
                Expr::col(("r", "page_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("r", "version")).equals(("p", "version"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "knowledge_categories"),
                "c",
                Expr::col(("c", "id")).equals(("r", "category_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "u",
                Expr::col(("u", "id")).equals(("p", "owner_id")),
            )
            .and_where(Expr::col(("p", "route")).is_in(["/rpc/wiki_page", "/rpc/wiki_pages_list"]))
            .take()
    }

    pub(super) fn wiki_reader_history() -> SelectStatement {
        Query::select()
            .columns([("r", "version"), ("r", "title"), ("r", "locale")])
            .expr_as(Expr::col(("u", "display_name")), "editor_name")
            .columns([("r", "created_at"), ("r", "published"), ("r", "content")])
            .from_as(("private", "wiki_reader_pages"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "wiki_revisions"),
                "r",
                Expr::col(("r", "page_id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "u",
                Expr::col(("u", "id")).equals(("r", "editor_id")),
            )
            .and_where(Expr::col(("p", "route")).eq("/rpc/wiki_page_history"))
            .and_where(Expr::col(("p", "editor")).or(Expr::col(("r", "published"))))
            .take()
    }

    #[test]
    fn wiki_reader_views_keep_route_version_and_history_visibility() {
        use sea_query::PostgresQueryBuilder;
        let actor = wiki_reader_actor().to_string(PostgresQueryBuilder);
        let pages = wiki_reader_pages().to_string(PostgresQueryBuilder);
        let current = wiki_reader_current().to_string(PostgresQueryBuilder);
        let history = wiki_reader_history().to_string(PostgresQueryBuilder);
        assert!(actor.contains("wiki_target") && actor.contains("wiki_link"));
        assert!(actor.contains("wiki_course_template_choices") && actor.contains("save_wiki_page"));
        assert!(pages.contains("published_version") && pages.contains("wiki_revision_attachments"));
        assert!(pages.contains("attachment_access") && pages.contains("editor"));
        assert!(current.contains("wiki_revisions") && current.contains("content_text"));
        assert!(current.contains("category_label_de") && current.contains("wiki_page"));
        assert!(history.contains("editor_id") && history.contains("published"));
        assert!(history.contains("wiki_page_history"));
    }
}
mod templates {
    //! Template choices visible from a wiki page editor or course link.
    use crate::commands::distinct;
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin},
        Query, SelectStatement,
    };

    fn exists_from(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
    ) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn wiki_reader_templates() -> SelectStatement {
        let revision_link = Expr::exists(
            exists_from("private", "wiki_revision_course_templates", "x")
                .and_where(Expr::col(("x", "page_id")).equals(("p", "id")))
                .and_where(Expr::col(("x", "revision")).equals(("p", "version")))
                .and_where(Expr::col(("x", "template_id")).equals(("t", "id")))
                .take(),
        );
        let choices = Expr::col(("p", "route"))
            .eq("/rpc/wiki_course_template_choices")
            .and(Expr::col(("p", "editor")))
            .and(Expr::col(("p", "archived")).not())
            .and(distinct(
                Expr::col(("p", "version")),
                Expr::col(("p", "published_version")),
            ))
            .and(Expr::col(("t", "archived_at")).is_null());
        let linked = Expr::col(("p", "route"))
            .eq("/rpc/wiki_course_templates")
            .and(revision_link);
        let route_gate = choices.or(linked);

        let organisation_specific = Expr::col(("p", "org_key"))
            .is_not_null()
            .and(Expr::col(("t", "owner_organisation_id")).equals(("p", "org_key")))
            .and(
                Expr::col(("p", "org_key")).in_subquery(
                    Query::select()
                        .column("organisation_id")
                        .from(("private", "dashboard_memberships"))
                        .take(),
                ),
            );

        let client = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("client"))
                .take(),
        );
        let client_public_template = Expr::col(("t", "owner_organisation_id")).is_null().and(
            Expr::col(("t", "building_block_id"))
                .is_not_null()
                .or(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("public", "course_runs"), "r")
                        .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                        .and_where(Expr::col(("r", "organisation_id")).is_not_null())
                        .take(),
                )
                .not()),
        );
        let client_filter = client.not().or(client_public_template);

        let owner_lms = Expr::col(("t", "owner_organisation_id")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "reader_lms_clients"))
                .take(),
        );
        let all_runs_lms = Expr::exists(
            exists_from("private", "reader_lms_clients", "m")
                .and_where(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("public", "course_runs"), "r")
                        .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                        .and_where(
                            Expr::col(("r", "organisation_id")).equals(("m", "organisation_id")),
                        )
                        .take(),
                ))
                .and_where(
                    Expr::exists(
                        Query::select()
                            .expr(1)
                            .from_as(("public", "course_runs"), "r")
                            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                            .and_where(distinct(
                                Expr::col(("r", "organisation_id")),
                                Expr::col(("m", "organisation_id")),
                            ))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        );
        let lecturer_run =
            Expr::exists(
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
                        "c",
                        Expr::col(("c", "job_id"))
                            .equals(("j", "id"))
                            .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                            .and(Expr::col(("c", "status")).eq("confirmed")),
                    )
                    .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                    .and_where(Expr::col(("t", "owner_organisation_id")).is_null().or(
                        Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")),
                    ))
                    .and_where(
                        Expr::exists(
                            Query::select()
                                .expr(1)
                                .from_as(("private", "reader_company_blocks"), "b")
                                .and_where(
                                    Expr::col(("b", "organisation_id"))
                                        .equals(("r", "organisation_id")),
                                )
                                .take(),
                        )
                        .not(),
                    )
                    .take(),
            );
        let course_manager = Expr::col(("a", "courses")).or(client_filter.and(
            owner_lms.or(Expr::col(("t", "owner_organisation_id"))
                .is_null()
                .and(all_runs_lms)
                .or(crate::reader_scope::teaching_role().and(lecturer_run))),
        ));
        let scope =
            organisation_specific.or(Expr::col(("p", "org_key")).is_null().and(course_manager));

        Query::select()
            .columns([("t", "id"), ("t", "title")])
            .expr_as(Expr::col(("t", "archived_at")).is_not_null(), "archived")
            .from_as(("private", "wiki_reader_pages"), "p")
            .join_as(
                CrossJoin,
                ("private", "wiki_reader_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                CrossJoin,
                ("public", "course_templates"),
                "t",
                Expr::val(true),
            )
            .and_where(route_gate)
            .and_where(scope)
            .take()
    }

    #[test]
    fn wiki_template_view_keeps_null_org_routes_and_audience_checks() {
        use sea_query::PostgresQueryBuilder;
        let sql = wiki_reader_templates().to_string(PostgresQueryBuilder);
        for fragment in [
            "/rpc/wiki_course_template_choices",
            "/rpc/wiki_course_templates",
            "published_version",
            "dashboard_memberships",
            "reader_lms_clients",
            "reader_company_blocks",
            "lecturer",
            "building_block_id",
            "IS DISTINCT FROM",
        ] {
            assert!(sql.contains(fragment), "missing {fragment}: {sql}");
        }
        assert!(sql.contains(r#""org_key" IS NULL"#));
        assert!(sql.contains(r#""org_key" IS NOT NULL"#));
    }
}
mod write {
    use crate::commands::{Commands, distinct, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn actor_route(route: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "wiki_reader_actor"))
                .and_where(Expr::col("route").eq(route))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let page_key = scalar_field("wiki_reader_actor", "page_key");
        let wiki = scalar_field("wiki_reader_actor", "wiki");
        let author_page = member("page_id", "wiki_author_page", "id");
        let categories = member("category_id", "wiki_author_category", "id");
        c.install_built(
        "wiki_author_",
        actor_route("/rpc/save_wiki_page"),
        &[
            (
                "category",
                "id",
                "public.knowledge_categories",
                Expr::col("kind")
                    .eq("wiki")
                    .and(Expr::col("archived").not()),
                "select,update(id)",
            ),
            (
                "create",
                "id,owner_id,current_version",
                "public.wiki_pages",
                Expr::col("owner_id")
                    .eq(uid())
                    .and(Expr::col("current_version").eq(1))
                    .and(Expr::col("id").eq(page_key.clone())),
                "insert",
            ),
            (
                "page",
                "id,current_version,published_version,archived,updated_at",
                "public.wiki_pages",
                Expr::col("id").eq(page_key.clone()).and(
                    Expr::col("owner_id")
                        .eq(uid())
                        .and(Expr::col("archived").not())
                        .or(wiki.clone()),
                ),
                "select,update(current_version,published_version,archived,updated_at)",
            ),
            (
                "revision",
                "page_id,version,title,locale,category_id,content,content_text,editor_id,published",
                "public.wiki_revisions",
                author_page
                    .and(Expr::col("editor_id").eq(uid()))
                    .and(Expr::col("published").not().or(wiki))
                    .and(categories),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("wiki.revision_saved"))
                    .and(member("resource_id", "wiki_author_page", "id")),
                "insert",
            ),
        ],
    )?;

        let editable_page = Query::select()
            .columns(["id", "current_version"])
            .from(("private", "wiki_edit_page"))
            .and_where(distinct(
                Expr::col("current_version"),
                Expr::col("published_version"),
            ))
            .take();
        let changed_page =
            Expr::tuple([Expr::col("page_id"), Expr::col("revision")]).in_subquery(editable_page);
        c.install_built(
            "wiki_edit_",
            actor_route("/rpc/manage_wiki_attachment"),
            &[
                (
                    "page",
                    "id,current_version,published_version",
                    "public.wiki_pages",
                    Expr::col("archived")
                        .not()
                        .and(Expr::col("id").eq(page_key))
                        .and(
                            Expr::col("owner_id")
                                .eq(uid())
                                .or(scalar_field("wiki_reader_actor", "wiki")),
                        ),
                    "select,update(id)",
                ),
                (
                    "document",
                    "id",
                    "public.documents",
                    member("id", "wiki_author_file", "id"),
                    "select,update(id)",
                ),
                (
                    "versions",
                    "id",
                    "public.document_versions",
                    member("id", "wiki_author_file", "version_id"),
                    "select,update(id)",
                ),
                (
                    "links",
                    "page_id,revision,version_id",
                    "private.wiki_revision_attachments",
                    changed_page.clone(),
                    "select,delete",
                ),
                (
                    "attach",
                    "page_id,revision,version_id,added_by",
                    "private.wiki_revision_attachments",
                    changed_page
                        .and(Expr::col("added_by").eq(uid()))
                        .and(member("version_id", "wiki_author_file", "version_id")),
                    "insert",
                ),
            ],
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn wiki_writes_keep_route_page_version_and_attachment_gates() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            assert!(sql.contains("/rpc/save_wiki_page"));
            assert!(sql.contains("/rpc/manage_wiki_attachment"));
            assert!(sql.contains(r#"SELECT "page_key" FROM "private"."wiki_reader_actor""#));
            assert!(sql.contains("wiki_author_file"));
            assert!(
                sql.contains(r#"WHERE "current_version" IS DISTINCT FROM "published_version""#)
            );
            assert!(sql.contains("select,delete"));
            assert!(sql.contains("wiki.revision_saved"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("wiki_reader_actor", read::wiki_reader_actor()),
    built_view!("wiki_reader_pages", read::wiki_reader_pages()),
    built_view!("wiki_reader_current", read::wiki_reader_current()),
    built_view!("wiki_reader_history", read::wiki_reader_history()),
    built_view!("wiki_reader_attachments", files::wiki_reader_attachments()),
    built_view!("wiki_reader_templates", templates::wiki_reader_templates()),
    built_view!("wiki_author_revisions", author_revisions()),
    built_view!("wiki_author_file", files::wiki_author_file()),
];

fn author_revisions() -> SelectStatement {
    Query::select()
        .column(("r", "created_at"))
        .from_as(("public", "wiki_revisions"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "wiki_reader_actor"),
            "a",
            Expr::col(("a", "route"))
                .eq("/rpc/save_wiki_page")
                .and(Expr::col(("r", "editor_id")).equals(("a", "id"))),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
