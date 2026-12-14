//! Package imports, download grants, and edition-specific course actions.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, assessments, canonical::canonical,
    editor, parse_uuid_bytes, period::utc, workspace,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
mod academy;
mod downloads;
mod imports;
mod wiki;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 PACKAGES_ROUTES,PackagesRequest,packages;
 Collection(imports::Input),"course_h5p_collection_import",true,imports::collection;
 Question(imports::Input),"course_h5p_question_import",true,imports::question;
 H5p(downloads::Download),"course_h5p_download",false,downloads::h5p;
 Scorm(downloads::Download),"course_scorm_download",false,downloads::scorm;
 Peer(downloads::Peer),"course_peer_feedback_attachment",false,downloads::peer;
 Delivery(Report),"report_course_xapi_delivery",true,report;
 Draft(academy::Draft),"academy_create_course_draft",true,academy::draft;
 Learning(academy::ActionInput),"academy_learning_action",true,academy::action;
 Wiki(wiki::Reference),"manage_wiki_course_template",true,wiki::reference;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn ensure(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}
fn exact(v: &Value, keys: &[&str]) -> Result<()> {
    ensure(
        v.as_object()
            .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k))),
    )
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.contains('\0')).ok_or(BAD)
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn digest(v: Value) -> Vec<u8> {
    Sha256::digest(canonical(&v).as_bytes()).to_vec()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    p_run_id: String,
    p_through: String,
    p_submitted: i32,
    p_retries: i32,
    p_failure: Option<String>,
}
async fn report(db: &mut PgConnection, p: Report) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let submitted_through = p.p_through.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    let through = utc(submitted_through);
    ensure(
        p.p_submitted >= 0
            && p.p_retries >= 0
            && matches!(
                p.p_failure.as_deref(),
                None | Some(
                    "delivery" | "window_budget" | "window_too_dense" | "export_or_checkpoint"
                )
            ),
    )?;
    assessments::lock(db, &run, true).await?;
    sqlx::query("select id from private.assessment_course where manager")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current: Option<String> =
        sqlx::query_scalar("select through::text from private.package_write_status for update")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(at) = current {
        if super::period::stamp(&at)? <= submitted_through {
            sqlx::query("update private.package_write_status set through=$1::text::timestamptz,reported_at=$5::text::timestamptz,submitted=$2,retries=$3,failure=$4").bind(through).bind(p.p_submitted).bind(p.p_retries).bind(p.p_failure).bind(jiff::Timestamp::now().to_string()).execute(db).await?;
        }
    } else {
        sqlx::query("insert into private.package_write_status(run_id,through,reported_at,submitted,retries,failure) values($1::text::uuid,$2::text::timestamptz,$6::text::timestamptz,$3,$4,$5)").bind(run).bind(through).bind(p.p_submitted).bind(p.p_retries).bind(p.p_failure).bind(jiff::Timestamp::now().to_string()).execute(db).await?;
    }
    Ok(json!(true))
}
