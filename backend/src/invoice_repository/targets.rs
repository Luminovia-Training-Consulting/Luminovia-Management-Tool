//! Discovery returns only authorised identifiers and labels. Loading a record
//! still requires a separate plan read with the resource's own access checks.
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
#[serde(deny_unknown_fields)]
struct Search {
    p_kind: String,
    p_query: Option<String>,
    p_after_id: Option<String>,
    p_limit: Option<i32>,
}
async fn search(db: &mut PgConnection, p: Search) -> Result<Value> {
    let enabled: bool =
        sqlx::query_scalar("select coalesce(lms,false) from private.target_catalogue_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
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
    let needle: String =
        sqlx::query_scalar("select lower($2::text),set_config('luminovia.target_kind',$1,true)")
            .bind(&p.p_kind)
            .bind(search.trim_matches(' '))
            .fetch_one(&mut *db)
            .await?;
    let mut rows = candidates(db, &p.p_kind, &needle, p.p_after_id, limit).await?;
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

/// Common ISO prefixes are exact timestamp ranges. A substring like "08-01"
/// can occur in different years, so it needs the general candidate path.
fn date_range(needle: &str) -> Option<(String, String)> {
    use super::period::{date, midnight, utc};
    use jiff::{ToSpan, tz::TimeZone};
    let (first, end) = match needle.len() {
        4 => {
            let start = date(&format!("{needle}-01-01"))?;
            (start, start.checked_add(12.months()).ok()?)
        }
        7 => {
            let start = date(&format!("{needle}-01"))?;
            (start, start.checked_add(1.month()).ok()?)
        }
        10 => {
            let start = date(needle)?;
            (start, start.tomorrow().ok()?)
        }
        _ => return None,
    };
    Some((
        utc(midnight(first, &TimeZone::UTC).ok()?),
        utc(midnight(end, &TimeZone::UTC).ok()?),
    ))
}

/// Usually one index-ordered page suffices. Search terms that can span two
/// labels or include the generated UTC date need a post-filter. In that case
/// continue by the last candidate, never truncate the public page early.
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
    let dates = if kind == "course_run" {
        date_range(needle)
    } else {
        None
    };
    let composite = composite && dates.is_none();
    let batch = if composite { 256 } else { limit + 1 };
    let mut found = Vec::with_capacity((limit + 1) as usize);
    loop {
        // Preserve the database's Unicode case folding and literal search
        // semantics. Ordinary searches retain the indexed ID cursor and limit.
        let page = sqlx::query(
          "select t.id::text as id,t.label,t.secondary,t.starts_at::text as first_at,
             case when $3 then lower(t.label) end as folded,
             case when $3 then lower(t.secondary) end as translated
           from private.target_catalogue_fields_v2 t
           where ($1::text is null or t.id>$1::text::uuid) and (t.label is not null or $5)
             and ($2::text='' or $3 or (t.starts_at >= $6::text::timestamptz and t.starts_at < $7::text::timestamptz)
                  or strpos(lower(t.label),$2)>0 or strpos(lower(t.secondary),$2)>0 or strpos(t.id::text,$2)>0)
           order by t.id limit $4")
           .bind(after.as_deref()).bind(needle).bind(composite).bind(batch).bind(bilingual)
           .bind(dates.as_ref().map(|range|range.0.as_str()))
           .bind(dates.as_ref().map(|range|range.1.as_str()))
           .fetch_all(&mut *db).await?;
        for row in &page {
            let key: &str = row.try_get("id")?;
            let primary: Option<&str> = row.try_get("label")?;
            let secondary: Option<&str> = row.try_get("secondary")?;
            let secondary = secondary.filter(|s| Some(*s) != primary);
            let date = row
                .try_get::<Option<&str>, _>("first_at")?
                .map(super::period::stamp)
                .transpose()?
                .map(|at| jiff::tz::TimeZone::UTC.to_datetime(at).date().to_string());
            if composite && !key.contains(needle) {
                let folded = row.try_get("folded")?;
                let translated = if secondary.is_some() {
                    row.try_get("translated")?
                } else {
                    None
                };
                if !label(folded, translated, date.as_deref()).contains(needle) {
                    continue;
                }
            }
            found.push((key.to_owned(), label(primary, secondary, date.as_deref())));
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
