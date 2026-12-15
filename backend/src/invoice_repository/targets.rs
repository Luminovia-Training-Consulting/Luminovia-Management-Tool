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
    let enabled =
        sqlx::query_scalar::<_, Option<bool>>("select lms from private.target_catalogue_actor")
            .fetch_optional(&mut *db)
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
    sqlx::query("select set_config('luminovia.target_kind',$1,true)")
        .bind(&p.p_kind)
        .execute(&mut *db)
        .await?;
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
        if matches!(c, '%' | '_' | '!') {
            pattern.push('!');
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
        let page = sqlx::query(
            "select t.id::text as id,t.label,t.secondary
           from private.target_catalogue_fields_v3 t
           where ($1::text is null or t.id>$1::text::uuid) and (t.label is not null or $2)
             and ($3::text is null or t.label ilike $3 escape '!' or t.secondary ilike $3 escape '!'
                  or t.id::text ilike $3 escape '!')
           order by t.id limit $4",
        )
        .bind(after.as_deref())
        .bind(bilingual || kind == "lecturer")
        .bind(pattern.as_deref())
        .bind(batch)
        .fetch_all(&mut *db)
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
