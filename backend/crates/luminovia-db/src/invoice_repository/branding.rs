//! Public academy styling and separately versioned branding edits.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, no_arguments};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

pub(crate) mod changes;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 BRANDING_ROUTES,BrandingRequest,branding;
 Name(Empty),"academy_public_branding",false,name;
 Logo(Empty),"academy_public_logo",false,logo;
 Icon(Empty),"academy_pwa_icon",false,icon;
 Links(Empty),"academy_public_brand_links",false,links;
 UpdateLinks(changes::Links),"save_academy_public_brand_links",true,changes::links;
 UpdateBrand(changes::Name),"save_academy_public_branding",true,changes::name;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "BrandingEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
const NAME: &str = "/rpc/academy_public_branding";
const LOGO: &str = "/rpc/academy_public_logo";
const ICON: &str = "/rpc/academy_pwa_icon";
const LINKS: &str = "/rpc/academy_public_brand_links";

pub(super) fn public_read(path: &str) -> bool {
    matches!(path, NAME | LOGO | ICON | LINKS)
}

mod dao;
async fn read(db: &mut PgConnection, path: &str) -> Result<Value> {
    let edition = crate::invoice_repository::projection_dao::branding_installation()
        .scalar_optional::<String>(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition == "internal" && !matches!(path, NAME | LOGO) {
        return Ok(Value::Null);
    }
    let Some(row) = dao::public_fields(db, path).await? else {
        return Ok(Value::Null);
    };
    // Keep each public response an explicit allowlist. The icon probe must
    // never include the underlying icon bytes or scanner metadata.
    let mut output = json!({
        "installation_id":row.try_get::<&str,_>("installation_id")?,
        "version":row.try_get::<i32,_>("version")?,
    });
    let fields: &[&str] = match path {
        NAME => &["name", "short_name", "theme_color"],
        LINKS => &["support_url", "privacy_url", "legal_url", "terms_url"],
        ICON => {
            output["custom"] = json!(row.try_get::<bool, _>("custom")?);
            &[]
        }
        LOGO => {
            let bytes: Option<Vec<u8>> = row.try_get("png")?;
            output["png_base64"] = json!(bytes.map(|png| STANDARD.encode(png)));
            &[]
        }
        _ => return Err(DENIED),
    };
    for &field in fields {
        output[field] = json!(row.try_get::<Option<&str>, _>(field)?);
    }
    Ok(output)
}
async fn name(db: &mut PgConnection, _: Empty) -> Result<Value> {
    read(db, NAME).await
}
async fn logo(db: &mut PgConnection, _: Empty) -> Result<Value> {
    read(db, LOGO).await
}
async fn icon(db: &mut PgConnection, _: Empty) -> Result<Value> {
    read(db, ICON).await
}
async fn links(db: &mut PgConnection, _: Empty) -> Result<Value> {
    read(db, LINKS).await
}

impl InvoiceRepository {
    /// The anonymous transport can only invoke the four constant GET probes.
    /// Authenticated traffic must use the normal transaction and challenge checks.
    pub async fn public_branding(&self, path: &str, body: &[u8]) -> Result<Vec<u8>> {
        let route = match path.strip_prefix("/rest/v1") {
            Some(NAME) => NAME,
            Some(LOGO) => LOGO,
            Some(ICON) => ICON,
            Some(LINKS) => LINKS,
            _ => return Err(DENIED),
        };
        if !body.is_empty() && no_arguments(body).is_none() {
            return Err(BAD);
        }
        let mut tx =
            super::session_dao::public_read(&self.reader, route, super::session_dao::Method::Get)
                .await?;
        let output = read(&mut tx, route).await?;
        tx.commit().await?;
        serde_json::to_vec(&output).map_err(|_| INVALID)
    }
}
