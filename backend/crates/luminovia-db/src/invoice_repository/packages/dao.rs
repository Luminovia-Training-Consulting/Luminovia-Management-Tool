use super::{CONFLICT, DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Asterisk, Expr, ExprTrait, LockType, Order, Query, UnionType};
use sqlx::postgres::PgRow;
pub(super) enum Gate {
    Editor,
    Assessment,
    Wiki { remove: bool },
}
pub(super) async fn check(db: &mut PgConnection, gate: Gate) -> Result<()> {
    let mut q = Query::select();
    match gate {
        Gate::Editor => {
            q.column("manager")
                .from(("private", "editor_actor"))
                .and_where(Expr::col("manager"));
        }
        Gate::Assessment => {
            q.column("id")
                .from(("private", "assessment_course"))
                .and_where(Expr::col("manager"));
        }
        Gate::Wiki { remove } => {
            q.column("id")
                .from(("private", "package_wiki_templates"))
                .lock(LockType::Share);
            if !remove {
                q.and_where(Expr::col("archived_at").is_null());
            }
        }
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn template(db: &mut PgConnection, course: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("template_id"))
            .from(("private", "editor_runs"))
            .and_where(Expr::col("id").eq(uuid(course)))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(
                Expr::col("organisation_id").in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "editor_companies"))
                        .take(),
                ),
            ),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(CONFLICT)
}
pub(super) enum File {
    Peer(i32),
    Package(bool),
}
pub(super) async fn file(db: &mut PgConnection, file: File) -> Result<PgRow> {
    let (table, condition) = match file {
        File::Peer(round) => ("package_attachment", Expr::col("round_number").eq(round)),
        File::Package(h5p) => ("package_download", Expr::col("h5p").eq(h5p)),
    };
    let (sql, args) = statement(
        Query::select()
            .column(Asterisk)
            .from(("private", table))
            .and_where(condition),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn links(
    db: &mut PgConnection,
    template: &str,
    revision: i32,
) -> Result<Vec<String>> {
    let part = |filter: Expr, limit: u64| {
        Query::select()
            .expr_as(text("template_id"), "template_id")
            .from(("private", "package_wiki_links"))
            .and_where(Expr::col("revision").eq(revision))
            .and_where(filter)
            .limit(limit)
            .take()
    };
    let target = part(Expr::col("template_id").eq(uuid(template)), 1);
    let others = part(
        Expr::col("template_id").ne(uuid(template)),
        crate::invoice_repository::wiki::LINK_LIMIT as u64,
    );
    let (sql, args) = statement(
        Query::select()
            .column("template_id")
            .from_subquery(target, "target")
            .union(UnionType::All, others),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn scope(db: &mut PgConnection) -> Result<(String, bool)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .column("manager")
            .from(("private", "assessment_course"))
            .and_where(Expr::col("staff"))
            .and_where(Expr::col("writable")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn existing(db: &mut PgConnection, hash: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("package_position").cast_as("int"))
            .expr(text("question_id"))
            .expr(text("attribution"))
            .expr(text("content"))
            .from(("private", "package_imports"))
            .and_where(Expr::col("package_sha256").eq(hash.to_owned()))
            .order_by("package_position", Order::Asc)
            .limit(21),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) enum Batch<'a> {
    Heads {
        org: &'a str,
    },
    Revisions {
        contents: Vec<String>,
        title: &'a str,
    },
    Imports {
        org: &'a str,
        hash: &'a str,
        credits: Vec<String>,
    },
}
pub(super) async fn insert(db: &mut PgConnection, keys: &[String], batch: Batch<'_>) -> Result<()> {
    let mut q = Query::insert();
    let actor = || crate::invoice_repository::builder::auth_uid();
    let json = |s: String| Expr::val(s).cast_as("text").cast_as("jsonb");
    match batch {
        Batch::Heads { org } => {
            q.into_table(("private", "package_write_heads")).columns([
                "id",
                "organisation_id",
                "author_id",
                "revision",
            ]);
            for key in keys {
                q.values_panic([uuid(key), uuid(org), actor(), 1.into()]);
            }
        }
        Batch::Revisions { contents, title } => {
            if contents.len() != keys.len() {
                return Err(CONFLICT);
            }
            q.into_table(("private", "package_write_revisions"))
                .columns([
                    "question_id",
                    "revision",
                    "content",
                    "topic",
                    "difficulty",
                    "archived",
                    "created_by",
                ]);
            for (key, content) in keys.iter().zip(contents) {
                q.values_panic([
                    uuid(key),
                    1.into(),
                    json(content),
                    title.to_owned().into(),
                    Expr::val("introductory"),
                    false.into(),
                    actor(),
                ]);
            }
        }
        Batch::Imports { org, hash, credits } => {
            if credits.len() != keys.len() {
                return Err(CONFLICT);
            }
            q.into_table(("private", "package_write_imports")).columns([
                "organisation_id",
                "package_sha256",
                "package_position",
                "question_id",
                "attribution",
                "imported_by",
            ]);
            for (i, (key, credit)) in keys.iter().zip(credits).enumerate() {
                q.values_panic([
                    uuid(org),
                    hash.to_owned().into(),
                    (i as i32 + 1).into(),
                    uuid(key),
                    json(credit),
                    actor(),
                ]);
            }
        }
    }
    let (sql, args) = statement(&q);
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != keys.len() as u64
    {
        return Err(CONFLICT);
    }
    Ok(())
}
