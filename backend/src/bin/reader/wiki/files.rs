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
