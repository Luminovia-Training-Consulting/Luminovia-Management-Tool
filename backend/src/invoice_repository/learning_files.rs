//! Course file library. Every command uses a single serializable transaction
//! for entitlement checks, ordered row locks, changes and audit evidence.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::Cursor, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod archive;
mod library;
pub(super) mod metadata;
pub(super) mod publish;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 LEARNING_FILES_ROUTES,LearningFilesRequest,learning_files;
 History(library::History),"course_material_metadata_history",false,library::history;
 Targets(library::Targets),"course_material_reuse_targets",false,library::targets;
 Usage(library::Usage),"course_material_usage",false,library::usage;
 Search(library::Search),"search_course_materials",false,library::search;
 Metadata(metadata::Edit),"set_course_material_metadata",true,metadata::edit;
 Reuse(publish::Reuse),"reuse_course_material",true,publish::reuse;
 Academy(publish::Action),"academy_course_material_action",true,publish::academy;
 Archive(archive::List),"archived_personal_materials",false,archive::list;
 Restore(archive::Restore),"restore_personal_material",true,archive::restore;
 Inspect(archive::Inspect),"inspect_retained_course_files",true,archive::inspect;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(k)? == Some(true))
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn staff(r: &PgRow) -> Result<bool> {
    Ok(flag(r, "manager")? || flag(r, "teacher")?)
}
fn internal(r: &PgRow) -> Result<bool> {
    Ok(text(r, "edition")? == "internal")
}
pub(super) fn reusable(r: &PgRow) -> Result<bool> {
    Ok(staff(r)?
        && flag(r, "mine")?
        && flag(r, "owned")?
        && flag(r, "unfenced")?
        && flag(r, "valid_hash")?
        && (internal(r)? || flag(r, "scanned")?)
        && text(r, "category")? == "material"
        && text(r, "status")? == "clean"
        && r.try_get::<Option<&str>, _>("deleted")?.is_none())
}
fn owner(r: &PgRow, kind: &str) -> Result<bool> {
    Ok(flag(r, "manager")?
        || (flag(r, "client")? && kind == "company")
        || (flag(r, "teacher")? && kind == "lecturer"))
}
fn editable(r: &PgRow) -> Result<bool> {
    if !staff(r)? || !flag(r, "unfenced")? || !flag(r, "writable")? {
        return Ok(false);
    }
    let mine = flag(r, "mine")? && flag(r, "owned")?;
    if !internal(r)? {
        return Ok(mine && flag(r, "scanned")? && owner(r, text(r, "ownership_kind")?)?);
    }
    Ok(flag(r, "manager")?
        || mine
        || (flag(r, "client")?
            && flag(r, "hashed")?
            && (matches!(text(r, "audience")?, "all" | "client")
                || (text(r, "ownership_kind")? == "company" && flag(r, "standard_file")?))))
}
async fn source(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let row=sqlx::query("select r.*,r.run_id::text run,r.version_id::text file,r.organisation_id::text org,r.deleted_at::text deleted
        from private.learning_file_visible r where r.id=$1::text::uuid and (r.manager or r.teacher)")
        .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(row)
}
async fn setting(db: &mut PgConnection, key: &str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(format!("luminovia.material_{key}"))
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}
async fn require(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    sql: &'static str,
    action: &str,
    key: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(sql)
        .bind(action)
        .bind(key)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
