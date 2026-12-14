use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Download {
    p_run_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Peer {
    p_run_id: String,
    p_round_number: i32,
    p_version_id: String,
}
async fn context(db: &mut PgConnection, run: &str, version: &str) -> Result<String> {
    let key = id(version)?;
    sqlx::query("select set_config('luminovia.materials_run',$1,true),set_config('luminovia.package_version',$2,true)").bind(id(run)?).bind(&key).execute(db).await?;
    Ok(key)
}
fn grant(r: sqlx::postgres::PgRow, key: &str, kind: &str) -> Result<Value> {
    let mime = r.try_get::<&str, _>("mime_type")?;
    let receipt = r
        .try_get::<Option<&str>, _>("scanner_version")?
        .ok_or(DENIED)?;
    let edition = r.try_get::<&str, _>("edition")?;
    let validated = receipt.starts_with("ClamAV ")
        || receipt == "Luminovia file format validation v1"
        || matches!(edition, "customer-managed" | "customer-self-hosted")
            && receipt == "Academy file validation v1 (no malware scan)";
    let hash = r.try_get::<Option<&str>, _>("sha256")?.ok_or(DENIED)?;
    if !validated
        || r.try_get::<&str, _>("kind")? != kind
        || r.try_get::<&str, _>("document_status")? != "clean"
        || r.try_get::<&str, _>("status")? != "clean"
        || hash != r.try_get::<&str, _>("expected_sha256")?
    {
        return Err(DENIED);
    }
    let mut data =
        json!({"version_id":key,"size_bytes":r.try_get::<i64,_>("bytes")?,"sha256":hash});
    if kind == "portfolio_evidence" {
        let name = match mime {
            "application/pdf" => "peer-attachment.pdf",
            "text/plain" => "peer-attachment.txt",
            _ => return Err(DENIED),
        };
        data["name"] = json!(name);
        data["mime_type"] = json!(mime);
    } else {
        if mime != "application/zip" {
            return Err(DENIED);
        }
        data["name"] = json!(r.try_get::<&str, _>("original_name")?);
    }
    Ok(data)
}
pub(super) async fn peer(db: &mut PgConnection, p: Peer) -> Result<Value> {
    let key = context(db, &p.p_run_id, &p.p_version_id).await?;
    let r = sqlx::query("select * from private.package_attachment where round_number=$1")
        .bind(p.p_round_number)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    grant(r, &key, "portfolio_evidence")
}
pub(super) async fn h5p(db: &mut PgConnection, p: Download) -> Result<Value> {
    download(db, p, true).await
}
pub(super) async fn scorm(db: &mut PgConnection, p: Download) -> Result<Value> {
    download(db, p, false).await
}
async fn download(db: &mut PgConnection, p: Download, h5p: bool) -> Result<Value> {
    let key = context(db, &p.p_run_id, &p.p_version_id).await?;
    let row = sqlx::query("select * from private.package_download where h5p=$1")
        .bind(h5p)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    grant(row, &key, if h5p { "h5p_package" } else { "scorm_package" })
}
