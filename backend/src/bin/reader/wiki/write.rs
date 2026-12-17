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
        assert!(sql.contains(r#"WHERE "current_version" IS DISTINCT FROM "published_version""#));
        assert!(sql.contains("select,delete"));
        assert!(sql.contains("wiki.revision_saved"));
    }
}
