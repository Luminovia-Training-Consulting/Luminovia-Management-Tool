use super::{PgConnection, Result, Terms};
use luminovia_backend::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, OnConflict, Query};
use sqlx::postgres::PgRow;
const BRAND: (&str, &str) = ("private", "academy_pdf_release_brand");
const ACCESS: (&str, &str) = ("private", "academy_course_access");
pub(super) async fn brand(
    db: &mut PgConnection,
    t: &Terms,
    name: &str,
    short: &str,
    color: &str,
) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(BRAND)
            .columns([
                "installation_id",
                "release_commit",
                "name",
                "short_name",
                "theme_color",
            ])
            .values_panic([
                uuid(&t.installation_id),
                Expr::val(t.release_commit.clone()),
                Expr::val(name.to_owned()),
                Expr::val(short.to_owned()),
                Expr::val(color.to_owned()),
            ])
            .on_conflict(
                OnConflict::columns(["installation_id", "release_commit"])
                    .do_nothing()
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(
        Query::select()
            .columns(["name", "short_name", "theme_color"])
            .from(BRAND)
            .and_where(Expr::col("installation_id").eq(uuid(&t.installation_id)))
            .and_where(Expr::col("release_commit").eq(t.release_commit.clone()))
            .lock(sea_query::LockType::Share),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn fences(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for (table, col, name) in [
        ("n", "nspname", "ns"),
        ("c", "relname", "name"),
        ("p", "polcmd", "polcmd"),
        ("t", "tgenabled", "tgenabled"),
    ] {
        q.expr_as(Expr::col((table, col)).cast_as("text"), name);
    }
    let schema = Expr::col(("n", "nspname"));
    let relation = Expr::col(("c", "relname"));
    let (sql, args) = statement(
        q.columns([("c", "relrowsecurity"), ("p", "polpermissive")])
            .from_as(("pg_catalog", "pg_class"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "n",
                Expr::col(("n", "oid")).equals(("c", "relnamespace")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("pg_catalog", "pg_policy"),
                "p",
                Expr::col(("p", "polrelid"))
                    .equals(("c", "oid"))
                    .and(Expr::col(("p", "polname")).eq("portal_internal_transport")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("pg_catalog", "pg_trigger"),
                "t",
                Expr::col(("t", "tgrelid"))
                    .equals(("c", "oid"))
                    .and(Expr::col(("t", "tgname")).eq("keep_installation_storage_private")),
            )
            .and_where(
                schema
                    .clone()
                    .eq("public")
                    .and(relation.clone().is_in([
                        "messages",
                        "message_reactions",
                        "chat_members",
                        "course_chat_activity",
                    ]))
                    .or(schema
                        .clone()
                        .eq("realtime")
                        .and(relation.clone().eq("messages")))
                    .or(schema
                        .eq("storage")
                        .and(relation.is_in(["buckets", "objects"]))),
            ),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn set(db: &mut PgConnection, t: &Terms, enabled: bool) -> Result<()> {
    let (sql, args) = if enabled {
        statement(
            Query::insert()
                .into_table(ACCESS)
                .columns(["installation_id", "release_commit"])
                .values_panic([
                    uuid(&t.installation_id),
                    Expr::val(t.release_commit.clone()),
                ])
                .on_conflict(
                    OnConflict::column("installation_id")
                        .update_column("release_commit")
                        .to_owned(),
                ),
        )
    } else {
        statement(
            Query::delete()
                .from_table(ACCESS)
                .and_where(Expr::col("installation_id").eq(uuid(&t.installation_id)))
                .and_where(Expr::col("release_commit").eq(t.release_commit.clone())),
        )
    };
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn release(db: &mut PgConnection, t: &Terms) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("release_commit")
            .from(ACCESS)
            .and_where(Expr::col("installation_id").eq(uuid(&t.installation_id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
