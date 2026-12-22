//! Discovery returns only authorised identifiers and labels. Loading a record
//! still requires a separate plan read with the resource's own access checks.
mod dao;
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 TARGETS_ROUTES,TargetsRequest,targets;
 Lookup(Search),"platform_json_targets",false,search;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformJsonTargetsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_kind: String,
    p_query: Option<String>,
    p_after_id: Option<String>,
    p_limit: Option<i32>,
}
async fn search(db: &mut PgConnection, p: Search) -> Result<Value> {
    let enabled = crate::invoice_repository::projection_dao::target_catalogue_actor()
        .scalar_optional::<Option<bool>>(&mut *db)
        .await?
        .ok_or(DENIED)?
        .unwrap_or(false);
    match p.p_kind.as_str() {
        "company_lms" | "company_class" | "learning_program" if !enabled => return Err(DENIED),
        "company"
        | "company_lms"
        | "company_dispatch_settings"
        | "course_template"
        | "course_run"
        | "job"
        | "lecturer"
        | "taxonomy_topic"
        | "company_class"
        | "company_contact"
        | "learning_program"
        | "training_venue"
        | "work_template"
        | "training_operational_preset"
        | "announcement_draft"
        | "announcement_publication" => {}
        _ => return Err(BAD),
    }
    let limit = p.p_limit.unwrap_or(20);
    let search = p.p_query.as_deref().unwrap_or_default();
    if !(1..=50).contains(&limit) || search.chars().count() > 120 || search.contains('\0') {
        return Err(BAD);
    }
    if let Some(after) = p.p_after_id.as_deref() {
        parse_uuid_bytes(after).map_err(|_| BAD)?;
    }
    local_context!(&mut *db, "target_kind" => &p.p_kind).await?;
    let needle = search.trim_matches(' ');
    let mut rows = candidates(db, &p.p_kind, needle, p.p_after_id, limit).await?;
    let next = if rows.len() > limit as usize {
        rows.pop();
        Some(rows.last().ok_or(INVALID)?.0.clone())
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(id, label)| json!({"id":id,"label":label}))
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"next_cursor":next}))
}
pub(super) async fn search_service(db: &mut PgConnection, args: Value) -> Result<Value> {
    search(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}

fn label(primary: Option<&str>, secondary: Option<&str>, day: Option<&str>) -> String {
    if let Some(date) = day {
        return format!("{} · {date}", primary.unwrap_or_default());
    }
    match (primary, secondary) {
        (Some(first), Some(second)) => format!("{first} / {second}"),
        (Some(first), None) => first.to_owned(),
        (None, Some(second)) => second.to_owned(),
        (None, None) => String::new(),
    }
}

/// Use a literal lookup for ordinary searches. Composite labels and dates
/// are assembled in Rust and can match across the stored field boundaries.
fn literal_pattern(term: &str) -> String {
    let mut pattern = String::with_capacity(term.len() + 2);
    pattern.push('%');
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

async fn candidates(
    db: &mut PgConnection,
    kind: &str,
    needle: &str,
    mut after: Option<String>,
    limit: i32,
) -> Result<Vec<(String, String)>> {
    use sqlx::Row;
    let bilingual = matches!(
        kind,
        "taxonomy_topic" | "announcement_draft" | "announcement_publication"
    );
    let composite = (bilingual && needle.contains('/'))
        || (kind == "course_run"
            && !needle.is_empty()
            && (needle.contains('·') || needle.bytes().all(|c| c.is_ascii_digit() || c == b'-')));
    let case = if composite {
        Some(super::text_case::Case::load(db).await?)
    } else {
        None
    };
    let folded = case.map(|policy| policy.lower(needle));
    let pattern = (!composite && !needle.is_empty()).then(|| literal_pattern(needle));
    let batch = if composite { 256 } else { limit + 1 };
    let mut found = Vec::with_capacity((limit + 1) as usize);
    loop {
        let page = dao::page(
            db,
            after.as_deref(),
            bilingual || kind == "lecturer",
            pattern.as_deref(),
            batch,
        )
        .await?;
        let first_slots = if kind == "course_run" {
            let ids = page
                .iter()
                .map(|row| row.try_get::<&str, _>("id"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            super::period::earliest(db, super::amendments::TARGET_STARTS, ids).await?
        } else {
            std::collections::HashMap::new()
        };
        for row in &page {
            let key: &str = row.try_get("id")?;
            let primary: Option<&str> = row.try_get("label")?;
            let primary = if kind == "lecturer" {
                Some(
                    primary
                        .map(|v| v.trim_matches(' '))
                        .filter(|v| !v.is_empty())
                        .unwrap_or(key),
                )
            } else {
                primary
            };
            let secondary: Option<&str> = row.try_get("secondary")?;
            let secondary = secondary.filter(|s| Some(*s) != primary);
            let date = first_slots
                .get(key)
                .copied()
                .map(|at| jiff::tz::TimeZone::UTC.to_datetime(at).date().to_string());
            let display = label(primary, secondary, date.as_deref());
            if let (Some(policy), Some(term)) = (case, folded.as_deref())
                && !key.contains(term)
                && !policy.lower(&display).contains(term)
            {
                continue;
            }
            found.push((key.to_owned(), display));
            if found.len() > limit as usize {
                return Ok(found);
            }
        }
        if page.len() < batch as usize {
            return Ok(found);
        }
        after = Some(page.last().ok_or(INVALID)?.try_get("id")?);
    }
}

#[test]
fn postgres_default_escape_keeps_user_wildcards_literal() {
    assert_eq!(literal_pattern(r"50%_!\x"), r"%50\%\_!\\x%");
}
