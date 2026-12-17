use crate::commands::{Commands, path, setting, setting_uuid, uid};
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query};

fn revision(name: &'static str) -> Expr {
    Expr::from(sea_query::Func::cust("nullif").arg(setting(name)).arg("")).cast_as("integer")
}
fn copied_from(table: &'static str, field: &'static str, attachment: bool) -> Expr {
    let source = if attachment {
        "learning_effect_previous_attachments"
    } else {
        "learning_effect_previous_templates"
    };
    let mut previous = Query::select();
    previous
        .expr(1)
        .from_as(("private", source), "a")
        .and_where(Expr::col(("a", "page_id")).equals((table, "page_id")))
        .and_where(Expr::col(("a", field)).equals((table, field)));
    if attachment {
        previous.and_where(Expr::col(("a", "added_by")).equals((table, "added_by")));
    }
    Expr::col("revision")
        .eq(revision("luminovia.wiki_effect_version"))
        .and(Expr::exists(previous))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let target = setting_uuid("luminovia.wiki_target");
    let prior = revision("luminovia.wiki_effect_previous");
    let next = Query::select()
        .expr(1)
        .from_as(("private", "wiki_author_page"), "p")
        .join_as(
            InnerJoin,
            ("public", "wiki_revisions"),
            "v",
            Expr::col(("v", "page_id"))
                .equals(("p", "id"))
                .and(Expr::col(("v", "editor_id")).eq(uid()))
                .and(Expr::col(("v", "version")).eq(revision("luminovia.wiki_effect_version"))),
        )
        .and_where(Expr::col(("p", "current_version")).eq(prior.clone()))
        .and_where(Expr::col(("p", "id")).eq(target.clone()))
        .and_where(Expr::col(("v", "version")).eq(Expr::col(("p", "current_version")).add(1)))
        .take();
    let scope = path()
        .eq("/rpc/save_wiki_page")
        .and(setting("luminovia.wiki_revision_effect").eq("rust-v1"))
        .and(Expr::exists(next));
    let previous = Expr::col("page_id")
        .eq(target)
        .and(Expr::col("revision").eq(prior));
    c.install_built(
        "learning_effect_",
        scope,
        &[
            (
                "previous_attachments",
                "page_id,revision,version_id,added_by",
                "private.wiki_revision_attachments",
                previous.clone(),
                "select",
            ),
            (
                "previous_templates",
                "page_id,revision,template_id",
                "private.wiki_revision_course_templates",
                previous,
                "select",
            ),
            (
                "wiki_attachments",
                "page_id,revision,version_id,added_by",
                "private.wiki_revision_attachments",
                copied_from("wiki_revision_attachments", "version_id", true),
                "insert",
            ),
            (
                "wiki_templates",
                "page_id,revision,template_id",
                "private.wiki_revision_course_templates",
                copied_from("wiki_revision_course_templates", "template_id", false),
                "insert",
            ),
        ],
    )
}
