//! Draft and published revisions can diverge. Every dependent lookup starts
//! at the same reader-visible page version, including attachment downloads.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

#[path = "wiki/files.rs"]
mod files;
#[path = "wiki/read.rs"]
mod read;
#[path = "wiki/templates.rs"]
mod templates;
#[path = "wiki/write.rs"]
mod write;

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
