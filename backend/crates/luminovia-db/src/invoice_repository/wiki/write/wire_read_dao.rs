use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query, UnionType};
use sqlx::PgConnection;

pub(super) async fn remove(db: &mut PgConnection, version: String) -> super::super::Result<()> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "wiki_edit_links"))
            .and_where(Expr::col("version_id").eq(uuid(&version))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn attach(
    db: &mut PgConnection,
    page: String,
    revision: i32,
    version: String,
) -> super::super::Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "wiki_edit_attach"))
            .columns(["page_id", "revision", "version_id", "added_by"])
            .values_panic([
                uuid(&page),
                Expr::val(revision),
                uuid(&version),
                crate::invoice_repository::builder::auth_uid(),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn links(
    db: &mut PgConnection,
    version: &str,
) -> super::super::Result<Vec<String>> {
    let first = Query::select()
        .expr_as(Expr::col("version_id").cast_as("text"), "version_id")
        .from(("private", "wiki_edit_links"))
        .and_where(Expr::col("version_id").eq(uuid(version)))
        .limit(1)
        .take();
    let rest = Query::select()
        .expr_as(Expr::col("version_id").cast_as("text"), "version_id")
        .from(("private", "wiki_edit_links"))
        .and_where(Expr::col("version_id").ne(uuid(version)))
        .limit(super::super::LINK_LIMIT as u64)
        .take();
    let mut combined = Query::select();
    combined
        .column("version_id")
        .from_subquery(first, "current_link")
        .union(
            UnionType::All,
            Query::select()
                .column("version_id")
                .from_subquery(rest, "other_links")
                .take(),
        );
    let (sql, args) = statement(&combined);
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

// Both copies execute while the page remains locked. Preserve original attribution.
pub(super) async fn copy_revision_links(
    db: &mut PgConnection,
    next: i32,
) -> super::super::Result<()> {
    for (source, target, link, author) in [
        (
            "learning_effect_previous_attachments",
            "learning_effect_wiki_attachments",
            "version_id",
            true,
        ),
        (
            "learning_effect_previous_templates",
            "learning_effect_wiki_templates",
            "template_id",
            false,
        ),
    ] {
        let mut select = Query::select();
        select
            .column("page_id")
            .expr(Expr::val(next))
            .column(link)
            .from(("private", source));
        let mut columns = vec!["page_id", "revision", link];
        if author {
            select.column("added_by");
            columns.push("added_by");
        }
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", target))
                .columns(columns)
                .select_from_checked(select)
                .on_conflict(OnConflict::new().do_nothing().to_owned()),
        );
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    Ok(())
}
