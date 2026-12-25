use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Download {
    p_run_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CoursePeerFeedbackAttachmentInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Peer {
    p_run_id: String,
    p_round_number: i32,
    p_version_id: String,
}
async fn context(db: &mut PgConnection, run: &str, version: &str) -> Result<String> {
    let key = id(version)?;
    local_context!(db,
        "materials_run" => id(run)?,
        "package_version" => &key,
    )
    .await?;
    Ok(key)
}
fn grant(r: sqlx::postgres::PgRow, key: &str, kind: &str) -> Result<Value> {
    let mime = r.try_get::<&str, _>("mime_type")?;
    let receipt = r
        .try_get::<Option<&str>, _>("scanner_version")?
        .ok_or(DENIED)?;
    let edition = r.try_get::<&str, _>("edition")?;
    let validated = luminovia_domain::file_verification::accepted_file_receipt(receipt, edition);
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
    let r = dao::file(db, dao::File::Peer(p.p_round_number)).await?;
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
    let row = dao::file(db, dao::File::Package(h5p)).await?;
    grant(row, &key, if h5p { "h5p_package" } else { "scorm_package" })
}
