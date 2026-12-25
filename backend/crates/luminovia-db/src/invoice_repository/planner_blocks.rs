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
pub(super) mod assignment;
mod documents;
pub(crate) mod package;
pub use package::{block_load_template_hooks, block_load_times_hooks};
pub use review::block_edit_template_hooks;
mod documents_dao;
pub(crate) mod review;
mod slot_dao;
mod validation {
    //! Version 2 preserves the source values. Validation never rewrites the reviewed input.
    use super::*;
    pub(super) fn digest(s: &str) -> bool {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    }
    pub(super) fn label(s: &str, max: usize) -> bool {
        !s.is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
    }
    fn slug(s: &str, max: usize, uppercase: bool, dash: bool) -> bool {
        !s.is_empty()
            && s.len() <= max
            && s.bytes().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || c == b'_'
                    || uppercase && c.is_ascii_uppercase()
                    || dash && c == b'-'
            })
    }
    fn date_time(s: &str, zone: &TimeZone) -> Result<Timestamp> {
        if !matches!(s.len(), 22 | 25)
            || !s.is_ascii()
            || !(s.ends_with("+01:00") || s.ends_with("+02:00"))
        {
            return Err(BAD);
        }
        let (local, offset) = s.split_at(s.len() - 6);
        for (i, c) in local.bytes().enumerate() {
            let valid = match i {
                4 | 7 => c == b'-',
                10 => c == b'T',
                13 | 16 => c == b':',
                _ => c.is_ascii_digit(),
            };
            if !valid {
                return Err(BAD);
            }
        }
        let full = if local.len() == 16 {
            format!("{local}:00")
        } else {
            local.to_owned()
        };
        if &full[17..] > "59" || full.starts_with("0000") {
            return Err(BAD);
        }
        let wall = full.parse::<jiff::civil::DateTime>().map_err(|_| BAD)?;
        let at = format!("{full}{offset}")
            .parse::<Timestamp>()
            .map_err(|_| BAD)?;
        if zone.to_datetime(at) != wall {
            return Err(BAD);
        }
        Ok(at)
    }
    pub(super) fn sessions(item: &Value, zone: &TimeZone) -> Result<Vec<(Timestamp, Timestamp)>> {
        let raw = array(item, "sessions")?;
        if !(1..=60).contains(&raw.len()) {
            return Err(BAD);
        }
        let mut entries = Vec::new();
        for slot in raw {
            if slot.as_object().ok_or(BAD)?.len() != 2 {
                return Err(BAD);
            }
            let start = text(slot, "starts_at")?;
            let end = text(slot, "ends_at")?;
            let a = date_time(start, zone)?;
            let b = date_time(end, zone)?;
            if a >= b || start[..10] != end[..10] {
                return Err(BAD);
            }
            entries.push((start, a, b))
        }
        entries.sort_by_key(|s| s.0);
        if entries.windows(2).any(|p| p[0].2 > p[1].1) {
            return Err(BAD);
        }
        Ok(entries.into_iter().map(|(_, a, b)| (a, b)).collect())
    }
    fn files(item: &Value) -> Result<()> {
        let docs = array(item, "documents")?;
        let mut seen = HashSet::new();
        if docs.len() > 24 {
            return Err(BAD);
        }
        for file in docs {
            let name = text(file, "name")?;
            let path = text(file, "path")?;
            let hash = text(file, "sha256")?;
            if !label(name, 200)
                || name.contains(['/', '\\'])
                || !label(path, 420)
                || path.contains(['\\', ':'])
                || path.starts_with('/')
                || path.split('/').any(|p| matches!(p, "." | ".."))
                || !path.ends_with(&format!("/{name}"))
                || !digest(hash)
                || !seen.insert(hash)
                || !matches!(file["bytes"].as_u64(), Some(1..=10_485_760))
            {
                return Err(BAD);
            }
        }
        Ok(())
    }
    fn job(item: &Value) -> Result<()> {
        if !label(text(item, "module_key")?, 100)
            || !slug(text(item, "department")?, 48, false, false)
            || !item["provisional"].is_boolean()
            || !slug(text(item, "document_status")?, 80, true, true)
        {
            return Err(BAD);
        }
        for (field, max) in [
            ("description", 12000),
            ("code", 80),
            ("provisional_code", 80),
        ] {
            if !item[field].is_null() && text(item, field)?.chars().count() > max {
                return Err(BAD);
            }
        }
        if let Some(notes) = item.get("source_notes")
            && (!notes.is_object() || canonical(notes).len() > 12000)
        {
            return Err(BAD);
        }
        let flags = array(item, "review_flags")?;
        if flags.len() > 60
            || flags
                .iter()
                .any(|f| f.as_str().is_none_or(|s| s.chars().count() > 300))
        {
            return Err(BAD);
        }
        for field in [
            "customer_fee_cents",
            "target_margin_cents",
            "lecturer_budget_cents",
            "standard_fee_cents",
        ] {
            if !item[field].is_null() && item[field].as_u64().is_none_or(|n| n > 999_999_999_999) {
                return Err(BAD);
            }
        }
        Ok(())
    }
    pub(super) type Times = Vec<(Timestamp, Timestamp)>;
    pub(super) fn package(p: &Value) -> Result<HashMap<String, Times>> {
        let jobs = array(p, "jobs")?;
        let planning = array(p, "internal_schedule")?;
        if !p.is_object()
            || canonical(p).len() > 2_000_000
            || p["schema_version"] != 2
            || !slug(text(p, "source_key")?, 80, false, true)
            || !label(text(p, "source_version")?, 120)
            || !(1..=250).contains(&jobs.len())
            || planning.len() > 500
        {
            return Err(BAD);
        }
        let mut times = HashMap::new();
        let zone = TimeZone::get("Europe/Berlin").map_err(|_| INVALID)?;
        for (internal, items) in [(false, jobs), (true, planning)] {
            let mut keys = HashSet::new();
            for item in items {
                let key = text(item, "external_id")?;
                if !label(key, 160)
                    || !keys.insert(key)
                    || !(1..=200).contains(&text(item, "title")?.trim_matches(' ').chars().count())
                {
                    return Err(BAD);
                }
                files(item)?;
                let slots = sessions(item, &zone)?;
                if internal {
                    let first = zone.to_datetime(slots.first().ok_or(BAD)?.0).date();
                    let last = zone.to_datetime(slots.last().ok_or(BAD)?.0).date();
                    if !label(text(item, "role")?, 80)
                        || item["first_date"] != first.to_string()
                        || item["last_date"] != last.to_string()
                    {
                        return Err(BAD);
                    }
                } else {
                    job(item)?;
                    times.insert(key.into(), slots);
                }
            }
        }
        Ok(times)
    }
}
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ListTrainingBlockImportsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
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
    crate::invoice_repository::projection_dao::block_actor()
        .record_optional(db)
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
    local_context!(db, "block_id" => key).await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::BLOCK_LOG_EVENTS
        .record(db, format!("training_block.{action}"), key, &details)
        .await?;
    Ok(())
}
