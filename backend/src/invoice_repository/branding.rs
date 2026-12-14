//! Public academy styling and separately versioned branding edits.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, no_arguments};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod changes;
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
#[serde(deny_unknown_fields)]
struct Empty {}
const NAME: &str = "/rpc/academy_public_branding";
const LOGO: &str = "/rpc/academy_public_logo";
const ICON: &str = "/rpc/academy_pwa_icon";
const LINKS: &str = "/rpc/academy_public_brand_links";

pub(super) fn public_read(path: &str) -> bool {
    matches!(path, NAME | LOGO | ICON | LINKS)
}

async fn read(db: &mut PgConnection, path: &str) -> Result<Value> {
    let edition =
        sqlx::query_scalar::<_, String>("select edition::text from private.branding_installation")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if edition == "internal" {
        return Ok(Value::Null);
    }
    let source = match path {
        NAME => "select to_jsonb(b)::text from private.branding_name b",
        LINKS => "select to_jsonb(b)::text from private.branding_links b",
        ICON => "select to_jsonb(b)::text from private.branding_icon b",
        LOGO => {
            let Some(row) =
                sqlx::query("select installation_id::text,version,png from private.branding_logo")
                    .fetch_optional(db)
                    .await?
            else {
                return Ok(Value::Null);
            };
            let bytes: Option<Vec<u8>> = row.try_get("png")?;
            return Ok(
                json!({"installation_id":row.try_get::<String,_>("installation_id")?,"version":row.try_get::<i32,_>("version")?,"png_base64":bytes.map(|png|STANDARD.encode(png))}),
            );
        }
        _ => return Err(DENIED),
    };
    let Some(data) = sqlx::query_scalar::<_, String>(source)
        .fetch_optional(db)
        .await?
    else {
        return Ok(Value::Null);
    };
    serde_json::from_str(&data).map_err(|_| INVALID)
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
        let mut tx = self.reader.begin().await?;
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query(super::REQUEST)
            .bind(r#"{"role":"anon"}"#)
            .bind(route)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select set_config('request.method','GET',true) where auth.uid() is null and current_user='authenticated'").fetch_optional(&mut *tx).await?.ok_or(DENIED)?;
        let output = read(&mut tx, route).await?;
        tx.commit().await?;
        serde_json::to_vec(&output).map_err(|_| INVALID)
    }
}
