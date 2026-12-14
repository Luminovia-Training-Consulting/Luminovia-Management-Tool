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
    sqlx::query("select set_config('luminovia.target_kind',$1,true)")
        .bind(&p.p_kind)
        .execute(&mut *db)
        .await?;
    // Keep PostgreSQL's Unicode folding. Percent, underscore and backslash
    // are literal characters, including when a label itself contains them.
    let mut rows = sqlx::query_as::<_, (String, String)>(
        "select t.id::text,t.label from private.target_catalogue_labels t
 where ($1::text is null or t.id>$1::text::uuid) and t.label is not null
 and ($2::text='' or strpos(lower(t.label),lower($2))>0 or strpos(t.id::text,lower($2))>0)
 order by t.id limit $3",
    )
    .bind(p.p_after_id)
    .bind(search.trim_matches(' '))
    .bind(limit + 1)
    .fetch_all(db)
    .await?;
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
