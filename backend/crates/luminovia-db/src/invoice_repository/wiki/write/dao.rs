//! Wiki revisions and their activity receipts share the exact installer signature.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
    period::write_time,
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;

fn create_statement(key: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "wiki_author_create"))
        .columns(["id", "owner_id", "current_version"])
        .values_panic([
            uuid(key),
            crate::invoice_repository::builder::auth_uid(),
            Expr::Constant(1.into()),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(write, business("wiki_pages", "created", uuid(key)), None)
}
pub(super) async fn create(db: &mut PgConnection, key: &str) -> Result<(), Error> {
    let (sql, args) = statement(&create_statement(key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Revision<'a> {
    pub page: &'a str,
    pub version: i32,
    pub title: &'a str,
    pub locale: String,
    pub category: &'a str,
    pub content: String,
    pub plain: String,
    pub published: bool,
}
impl Revision<'_> {
    fn query(self) -> WithQuery {
        let write = Query::insert()
            .into_table(("private", "act_wiki_author_revision"))
            .columns([
                "page_id",
                "version",
                "title",
                "locale",
                "category_id",
                "content",
                "content_text",
                "editor_id",
                "published",
            ])
            .values_panic([
                uuid(self.page),
                Expr::val(self.version),
                Expr::val(self.title.to_owned()),
                Expr::val(self.locale),
                uuid(self.category),
                Expr::val(self.content).cast_as("text").cast_as("jsonb"),
                Expr::val(self.plain),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(self.published),
            ])
            .returning(Query::returning().columns(["id"]))
            .take();
        business_write(
            write,
            business("wiki_revisions", "created", Expr::col(("c", "id"))),
            None,
        )
    }
    pub(super) async fn append(self, db: &mut PgConnection) -> Result<(), Error> {
        let (sql, args) = statement(&self.query());
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}

fn head_statement(
    key: &str,
    next: i32,
    published: Option<i32>,
    archived: bool,
    at: String,
) -> WithQuery {
    let write = Query::update()
        .table(("private", "wiki_author_page"))
        .value("current_version", next)
        .value("published_version", published)
        .value("archived", archived)
        .value(
            "updated_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .returning(Query::returning().columns(["id"]))
        .take();
    // A first unpublished draft already has version 1. Touching only its creation
    // timestamp does not constitute a second page event. All later saves advance the version.
    let mut events = business("wiki_pages", "updated", Expr::col(("c", "id")));
    events.and_where(Expr::val(next > 1 || published.is_some() || archived));
    business_write(write, events, Some(Query::select().column("id").take()))
}
pub(super) async fn advance(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    published: Option<i32>,
    archived: bool,
) -> Result<bool, Error> {
    let (sql, args) = statement(&head_statement(
        key,
        next,
        published,
        archived,
        write_time(),
    ));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn wiki_activity_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            create_statement(""),
            head_statement("", 1, None, false, String::new()),
            Revision::default().query(),
        ]
        .map(wire)
    });
    static S: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            ("public.wiki_pages", "id", "all", &S[..2]),
            ("public.wiki_revisions", "id", "all", &S[2..]),
        ]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_bind_versions_and_content() {
        let hooks = wiki_activity_hooks();
        let marker = "private-probe";
        for (index, q) in [
            (0, create_statement(marker)),
            (0, head_statement(marker, 3, Some(3), false, marker.into())),
            (
                1,
                Revision {
                    page: marker,
                    content: marker.into(),
                    published: true,
                    ..Default::default()
                }
                .query(),
            ),
        ] {
            let sql = wire(q);
            assert!(!sql.contains(marker));
            assert!(hooks[index].3.contains(&sql.as_str()));
        }
    }
}
