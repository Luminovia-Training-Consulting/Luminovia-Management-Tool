use super::{DENIED, ICON, LINKS, LOGO, NAME, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;
use sqlx::{PgConnection, postgres::PgRow};
pub(super) async fn public_fields(db: &mut PgConnection, path: &str) -> Result<Option<PgRow>> {
    let (table, fields): (&str, &[&str]) = match path {
        NAME => ("branding_name", &["name", "short_name", "theme_color"]),
        LINKS => (
            "branding_links",
            &["support_url", "privacy_url", "legal_url", "terms_url"],
        ),
        ICON => ("branding_icon", &["custom"]),
        LOGO => ("branding_logo", &["png"]),
        _ => return Err(DENIED),
    };
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("installation_id"), "installation_id")
            .column("version")
            .columns(fields.iter().copied())
            .from(("private", table)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
