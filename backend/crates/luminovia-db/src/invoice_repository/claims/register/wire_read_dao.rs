use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn original_exists(
    db: &mut PgConnection,
    hash: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "receivable_original"))
            .and_where(Expr::col("document_sha256").eq(hash.to_owned())),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn credit(
    db: &mut PgConnection,
    invoice: &str,
    organisation: &str,
    note: super::Note,
    doc: &str,
    version: &str,
    hash: String,
) -> Result<String, sqlx::Error> {
    use crate::invoice_repository::builder::{text, uuid};
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "receivable_credit"))
            .columns([
                "invoice_id",
                "organisation_id",
                "registered_by",
                "reference",
                "issued_on",
                "currency",
                "amount",
                "reason",
                "document_id",
                "document_version_id",
                "document_sha256",
            ])
            .values_panic([
                uuid(invoice),
                uuid(organisation),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(note.reference.trim_matches(' ').to_owned()),
                Expr::val(note.issued_on).cast_as("text").cast_as("date"),
                Expr::val(note.currency),
                Expr::val(note.amount).cast_as("text").cast_as("numeric"),
                Expr::val(note.reason.trim_matches(' ').to_owned()),
                uuid(doc),
                uuid(version),
                Expr::val(hash),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
