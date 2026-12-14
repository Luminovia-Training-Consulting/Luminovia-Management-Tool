//! Imported training blocks, document binding, publication and moderated assignments.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    canonical::canonical,
    jobs, parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::cents,
    settlement::fixed,
};
use jiff::{Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
mod assignment;
mod documents;
mod package;
mod review;
mod validation;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 PLANNER_BLOCKS_ROUTES,PlannerBlocksRequest,planner_blocks;
 Preview(package::Preview),"preview_training_block_import",false,package::preview;
 Import(package::Import),"import_training_blocks",true,package::import;
 Schedule(Company),"training_block_internal_schedule",false,documents::schedule;
 Bind(documents::Bind),"bind_training_block_internal_documents",true,documents::bind;
 Imports(Company),"list_training_block_imports",false,review::imports;
 Offers(review::Offers),"list_training_block_offers",false,review::offers;
 Review(review::Job),"training_block_review",false,review::read;
 Edit(review::Edit),"review_training_block",true,review::edit;
 Respond(assignment::Response),"respond_to_training_block",true,assignment::respond;
 Confirm(assignment::Confirm),"confirm_training_block_assignment",true,assignment::confirm;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    p_organisation_id: String,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn array<'a>(item: &'a Value, field: &str) -> Result<&'a [Value]> {
    match item.get(field) {
        None => Ok(&[]),
        Some(Value::Array(rows)) => Ok(rows),
        _ => Err(BAD),
    }
}
fn text<'a>(item: &'a Value, field: &str) -> Result<&'a str> {
    item[field].as_str().ok_or(BAD)
}
async fn actor(db: &mut PgConnection) -> Result<(String, bool, bool)> {
    sqlx::query_as("select id::text,manager,teacher from private.block_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn manager(db: &mut PgConnection) -> Result<()> {
    if actor(db).await?.1 {
        Ok(())
    } else {
        Err(DENIED)
    }
}
async fn target(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.block_id',$1,true)")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.block_log_events(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)").bind(format!("training_block.{action}")).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
async fn rows(db: &mut PgConnection, query: &'static str, key: &str) -> Result<Vec<PgRow>> {
    bounded(sqlx::query(query).bind(key).fetch_all(db).await?)
}
