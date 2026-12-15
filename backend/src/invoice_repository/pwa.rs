//! Published assets only. Scanned uploads never participate in RPC dispatch.
use super::{InvoiceRepository, InvoiceSession, REQUEST, ReadError, arguments, parse_uuid_bytes};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod publish;
pub use publish::BrandUpload;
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
    Ok(json!(
        icon_bytes(db, input)
            .await?
            .map(|bytes| STANDARD.encode(bytes))
    ))
}

async fn icon_bytes(db: &mut PgConnection, input: Variant) -> Result<Option<Vec<u8>>> {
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
        _ => return Ok(None),
    };
    let png = sqlx::query_scalar::<_, Option<Vec<u8>>>(query)
        .bind(input.p_version)
        .fetch_optional(db)
        .await?
        .flatten();
    Ok(png)
}
impl InvoiceRepository {
    pub async fn public_pwa(&self, path: &str, body: &[u8]) -> Result<Vec<u8>> {
        let route = match path.strip_prefix("/rest/v1") {
            Some(MANIFEST) => MANIFEST,
            Some(ICON) => ICON,
            _ => return Err(DENIED),
        };
        let request = PwaRequest::parse(path, body).ok_or(BAD)?;
        let mut tx = self.public_asset_reader(route).await?;
        let result = request.invoke(&mut tx).await?;
        tx.commit().await?;
        serde_json::to_vec(&result).map_err(|_| INVALID)
    }
}

impl InvoiceRepository {
    // The JSON API and the public asset gateway share a read-only anonymous scope.
    async fn public_asset_reader(
        &self,
        route: &'static str,
    ) -> Result<sqlx::Transaction<'_, sqlx::Postgres>> {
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
        Ok(tx)
    }

    /// Avoid the RPC base64 and JSON roundtrip when serving raw PNGs.
    pub async fn public_academy_asset(
        &self,
        query: &str,
    ) -> Result<Option<(&'static str, Vec<u8>)>> {
        use super::file_worker::academy_public_asset_value;
        let pairs = form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .take(4)
            .collect::<Vec<_>>();
        if pairs.len() == 1 && pairs[0].0 == "mode" && pairs[0].1 == "academy-pwa-manifest" {
            let mut tx = self.public_asset_reader(MANIFEST).await?;
            let brand = manifest(&mut tx, Empty {}).await?;
            tx.commit().await?;
            let asset = academy_public_asset_value(&pairs, Some(&brand));
            let Some(data) = asset.get("manifest") else {
                return Ok(None);
            };
            let bytes = serde_json::to_vec(data).map_err(|_| INVALID)?;
            return Ok(Some(("application/manifest+json; charset=utf-8", bytes)));
        }
        let asset = academy_public_asset_value(&pairs, None);
        let Some(variant) = asset.get("variant").and_then(Value::as_str) else {
            return Ok(None);
        };
        let input = Variant {
            p_variant: variant.to_owned(),
            p_version: serde_json::from_value(asset["version"].clone()).map_err(|_| INVALID)?,
        };
        let mut tx = self.public_asset_reader(ICON).await?;
        let png = icon_bytes(&mut tx, input).await?;
        tx.commit().await?;
        // Same bounds as 76..=1_333_336 characters in the encoded RPC.
        Ok(png
            .filter(|data| (55..=1_000_002).contains(&data.len()))
            .map(|data| ("image/png", data)))
    }
}
