//! Published assets only. Scanned uploads never participate in RPC dispatch.
use super::{InvoiceRepository, InvoiceSession, REQUEST, ReadError, arguments, parse_uuid_bytes};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod publish;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const MANIFEST: &str = "/rpc/academy_pwa_manifest";
const ICON: &str = "/rpc/read_academy_pwa_icon";
pub(super) fn public_read(path: &str) -> bool {
    matches!(path, MANIFEST | ICON)
}
super::api_routes::api_routes! {
 PWA_ROUTES,PwaRequest,pwa;
 Manifest(Empty),"academy_pwa_manifest",false,manifest;
 Icon(Variant),"read_academy_pwa_icon",false,icon;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variant {
    p_variant: String,
    p_version: Option<i32>,
}

impl PwaRequest {
    /// Normalize a GET or HEAD to the same input as a JSON POST. A duplicate
    /// parameter must never silently select a different asset or version.
    pub fn get_body(path: &str, query: Option<&str>) -> Option<Vec<u8>> {
        let query = query.unwrap_or_default();
        match path.strip_prefix("/rest/v1")? {
            MANIFEST if query.is_empty() => Some(b"{}".to_vec()),
            ICON if query.len() <= 256 => {
                let mut variant = None;
                let mut version = None;
                for (k, v) in form_urlencoded::parse(query.as_bytes()) {
                    match k.as_ref() {
                        "p_variant" if variant.is_none() => variant = Some(v.into_owned()),
                        "p_version" if version.is_none() => version = Some(v.parse::<i32>().ok()?),
                        _ => return None,
                    }
                }
                let name = variant?;
                serde_json::to_vec(&json!({"p_variant":name,"p_version":version})).ok()
            }
            _ => None,
        }
    }
}

async fn manifest(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let Some(row)=sqlx::query("select version,name,short_name,theme_color,release_name,release_short_name,release_theme_color from private.pwa_manifest").fetch_optional(db).await? else{return Ok(Value::Null)};
    let value = |key: &str, release: &str, fallback: &str| -> Result<String> {
        Ok(row
            .try_get::<Option<String>, _>(key)?
            .or(row.try_get::<Option<String>, _>(release)?)
            .unwrap_or_else(|| fallback.to_owned()))
    };
    Ok(json!({"version":row.try_get::<i32,_>("version")?,
        "name":value("name","release_name","Academy")?,
        "short_name":value("short_name","release_short_name","Academy")?,
        "theme_color":value("theme_color","release_theme_color","#172b4b")?}))
}
async fn icon(db: &mut PgConnection, input: Variant) -> Result<Value> {
    let query = match input.p_variant.as_str() {
        "icon_192" => {
            "select icon_192 from private.pwa_icons where ($1::int is null or version=$1)"
        }
        "icon_512" => {
            "select icon_512 from private.pwa_icons where ($1::int is null or version=$1)"
        }
        "maskable_512" => {
            "select maskable_512 from private.pwa_icons where ($1::int is null or version=$1)"
        }
        _ => return Ok(Value::Null),
    };
    let png = sqlx::query_scalar::<_, Option<Vec<u8>>>(query)
        .bind(input.p_version)
        .fetch_optional(db)
        .await?
        .flatten();
    Ok(json!(png.map(|bytes| STANDARD.encode(bytes))))
}
impl InvoiceRepository {
    pub async fn public_pwa(&self, path: &str, body: &[u8]) -> Result<Vec<u8>> {
        let route = match path.strip_prefix("/rest/v1") {
            Some(MANIFEST) => MANIFEST,
            Some(ICON) => ICON,
            _ => return Err(DENIED),
        };
        let request = PwaRequest::parse(path, body).ok_or(BAD)?;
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
        sqlx::query(REQUEST)
            .bind(r#"{"role":"anon"}"#)
            .bind(route)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select 1 where auth.uid() is null and current_user='authenticated'")
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(DENIED)?;
        let result = request.invoke(&mut tx).await?;
        tx.commit().await?;
        serde_json::to_vec(&result).map_err(|_| INVALID)
    }
}
