//! Called only by the authenticated Files service after it has verified
//! the user's identity and validated the complete image content.
use super::*;
const LOGO: &str = "/service/publish_academy_scanned_logo";
const ICONS: &str = "/service/publish_academy_scanned_pwa_icon";
const CHANGE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logo {
    p_actor: String,
    p_expected_version: i32,
    p_png_hex: String,
    p_scanner: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Icons {
    p_actor: String,
    p_expected_version: i32,
    p_icon_192_base64: String,
    p_icon_512_base64: String,
    p_maskable_512_base64: String,
    p_scanners: [String; 3],
}
enum Asset {
    Logo {
        png: Vec<u8>,
        scanner: String,
    },
    Icons {
        small: Vec<u8>,
        large: Vec<u8>,
        mask: Vec<u8>,
        scanners: [String; 3],
    },
}
fn receipt(s: &str) -> Result<()> {
    if !(1..=160).contains(&s.chars().count()) || s.chars().any(char::is_control) {
        return Err(BAD);
    }
    Ok(())
}
// Keep the public byte ceiling inclusive while using the validator's
// exclusive limit. The shared validator checks CRCs and decoded scanlines.
fn png(bytes: Vec<u8>, inclusive_limit: usize, edge: Option<u32>) -> Result<Vec<u8>> {
    if !(57..=inclusive_limit).contains(&bytes.len()) {
        return Err(BAD);
    }
    let (width, height) = crate::invoice_repository::png::validate(
        &bytes,
        inclusive_limit.checked_add(1).ok_or(BAD)?,
    )
    .ok_or(BAD)?;
    if !(1..=512).contains(&width)
        || !(1..=512).contains(&height)
        || edge.is_some_and(|size| width != size || height != size)
    {
        return Err(BAD);
    }
    Ok(bytes)
}
fn icon(s: &str, limit: usize, edge: u32) -> Result<Vec<u8>> {
    if !(76..=limit.div_ceil(3) * 4).contains(&s.len()) || !s.len().is_multiple_of(4) {
        return Err(BAD);
    }
    png(STANDARD.decode(s).map_err(|_| BAD)?, limit, Some(edge))
}
fn logo(s: &str) -> Result<Vec<u8>> {
    if !(114..=524288).contains(&s.len())
        || !s.len().is_multiple_of(2)
        || !s
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(BAD);
    }
    let mut image = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        image.push(u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| BAD)?)
    }
    png(image, 262144, None)
}
/// Only constructors that validate every PNG can create a native upload.
/// Legacy service messages go through the same validator after decoding.
pub struct BrandUpload(Asset);

impl BrandUpload {
    pub fn logo(bytes: Vec<u8>) -> Result<Self> {
        Ok(Self(Asset::Logo {
            png: png(bytes, 262144, None)?,
            scanner: crate::file_verification::FILE_VALIDATION_RECEIPT.to_owned(),
        }))
    }

    pub fn icons(small: Vec<u8>, large: Vec<u8>, mask: Vec<u8>) -> Result<Self> {
        Ok(Self(Asset::Icons {
            small: png(small, 262144, Some(192))?,
            large: png(large, 1000000, Some(512))?,
            mask: png(mask, 1000000, Some(512))?,
            scanners: std::array::from_fn(|_| {
                crate::file_verification::FILE_VALIDATION_RECEIPT.to_owned()
            }),
        }))
    }
}

impl InvoiceRepository {
    pub async fn publish_brand_upload(
        &self,
        tenant: &str,
        actor: &str,
        expected: i32,
        upload: BrandUpload,
    ) -> Result<Value> {
        self.publish_asset(tenant, actor, expected, upload.0).await
    }

    /// Service transport only. Never dispatch a caller's signed or anonymous RPC here.
    pub async fn publish_academy_scanned_logo(&self, tenant: &str, body: &[u8]) -> Result<Value> {
        let p: Logo = arguments(body).ok_or(BAD)?;
        receipt(&p.p_scanner)?;
        let asset = Asset::Logo {
            png: logo(&p.p_png_hex)?,
            scanner: p.p_scanner,
        };
        self.publish_asset(tenant, &p.p_actor, p.p_expected_version, asset)
            .await
    }
    /// Service transport only. All three scanner receipts accompany the same revision.
    pub async fn publish_academy_scanned_pwa_icon(
        &self,
        tenant: &str,
        body: &[u8],
    ) -> Result<Value> {
        let p: Icons = arguments(body).ok_or(BAD)?;
        for scanner in &p.p_scanners {
            receipt(scanner)?;
        }
        let asset = Asset::Icons {
            small: icon(&p.p_icon_192_base64, 262144, 192)?,
            large: icon(&p.p_icon_512_base64, 1000000, 512)?,
            mask: icon(&p.p_maskable_512_base64, 1000000, 512)?,
            scanners: p.p_scanners,
        };
        self.publish_asset(tenant, &p.p_actor, p.p_expected_version, asset)
            .await
    }
    async fn publish_asset(
        &self,
        tenant: &str,
        actor: &str,
        expected: i32,
        asset: Asset,
    ) -> Result<Value> {
        parse_uuid_bytes(actor).map_err(|_| BAD)?;
        if expected < 0 {
            return Err(BAD);
        }
        let version = expected.checked_add(1).ok_or(CHANGE)?;
        let (route, event) = match &asset {
            Asset::Logo { .. } => (LOGO, "academy.logo.changed"),
            Asset::Icons { .. } => (ICONS, "academy.pwa_icon.changed"),
        };
        let pool = self.writer.as_ref().ok_or(ReadError::Unavailable)?;
        let mut tx = pool.begin().await?;
        sqlx::query("set transaction isolation level serializable, read write")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query(REQUEST)
            .bind("{}")
            .bind(route)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select set_config('luminovia.pwa_actor',$1,true) where current_user='authenticated' and auth.uid() is null")
           .bind(actor).fetch_optional(&mut *tx).await?.ok_or(DENIED)?;
        for guard in [
            "select installation_id from private.pwa_publish_installation for share",
            "select id from private.pwa_publish_actor for share",
            "select role from private.pwa_publish_roles order by role for share",
        ] {
            if sqlx::query(guard).fetch_all(&mut *tx).await?.is_empty() {
                return Err(DENIED);
            }
        }
        let installation: String =
            sqlx::query_scalar("select installation_id::text from private.pwa_publisher")
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(DENIED)?;
        if !installation.eq_ignore_ascii_case(tenant) {
            return Err(DENIED);
        }
        let response = match asset {
            Asset::Logo { png, scanner } => {
                sqlx::query("update private.pwa_publish_logo set version=$1,png=$2,scanner=$3 where version=$4 returning version")
                 .bind(version).bind(&png).bind(scanner).bind(expected).fetch_optional(&mut *tx).await?.ok_or(CHANGE)?;
                json!({"installation_id":installation,"version":version,"png_base64":STANDARD.encode(png)})
            }
            Asset::Icons {
                small,
                large,
                mask,
                scanners,
            } => {
                sqlx::query("update private.pwa_publish_icons set version=$1,icon_192=$2,icon_512=$3,maskable_512=$4,scanners=$5 where version=$6 returning version")
                 .bind(version).bind(small).bind(large).bind(mask).bind(scanners.to_vec()).bind(expected).fetch_optional(&mut *tx).await?.ok_or(CHANGE)?;
                json!({"installation_id":installation,"version":version,"custom":true})
            }
        };
        sqlx::query(crate::admin_activity::PWA_PUBLISH_AUDIT)
            .bind(actor)
            .bind(event)
            .bind(json!({"version":version,"using_release_default":false}).to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(response)
    }
}
