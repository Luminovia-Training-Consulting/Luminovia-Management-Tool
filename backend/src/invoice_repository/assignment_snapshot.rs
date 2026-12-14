//! Validate the course and capture only the job's positions under the
//! publication lock. An error aborts the parent claim, including savepoints.
use super::{ReadError, authoring, period::bounded, records::instant};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
#[path = "../assignment_snapshot_sql.rs"]
mod sql;

type Result<T> = std::result::Result<T, ReadError>;

// JSON null must replace a default; SQL NULL here means a missing key.
fn field(row: &PgRow, key: &str) -> Result<Option<Value>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(|raw| serde_json::from_str(raw).map_err(|_| ReadError::Invalid))
        .transpose()
}

fn config(row: &PgRow, company: bool) -> Result<Value> {
    let mut result = json!({});
    if let Some(mode) = field(row, "slot_mode")?.or(field(row, "base_mode")?) {
        result["mode"] = mode;
    }
    if company {
        result["meeting_platform"] = json!("company");
    } else {
        if let Some(platform) = field(row, "slot_platform")?.or(field(row, "base_platform")?) {
            result["meeting_platform"] = platform;
        }
    }
    let venue = row
        .try_get::<Option<&str>, _>("slot_venue")?
        .or(row.try_get::<Option<&str>, _>("base_venue")?);
    authoring::validate_session(
        result["mode"].as_str(),
        venue == Some("object"),
        result["meeting_platform"] == "company",
        // The effective URL is only used for validation. Never bind it
        // back as a statement parameter or include it in the envelope.
        field(row, "meeting_url")?.as_ref().and_then(Value::as_str),
    )?;
    Ok(result)
}

// Strip public fields already resolved above from both opaque fragments.
// Overridden private fields (even explicit nulls) come only from the delta.
struct Slot {
    order: (jiff::Timestamp, String, String),
    data: Value,
    omit_base: Vec<String>,
    omit_delta: Vec<String>,
    sealed: bool,
}
impl Slot {
    fn read(row: PgRow) -> Result<Option<Self>> {
        let company = row
            .try_get::<Option<bool>, _>("company_platform")?
            .unwrap_or(false);
        let config = config(&row, company)?;
        let Some(position) = row.try_get::<Option<String>, _>("position_id")? else {
            return Ok(None);
        };
        let id: String = row.try_get("session_id")?;
        let start = instant(row.try_get("starts_at")?)?;
        let end = instant(row.try_get("ends_at")?)?;
        let at = start.parse().map_err(|_| ReadError::Invalid)?;
        let base: Vec<String> = row.try_get("base_keys")?;
        let delta: Vec<String> = row.try_get("slot_keys")?;
        let mut omit_delta = vec!["mode".to_owned(), "meeting_platform".into()];
        if company {
            omit_delta.extend([
                "meeting_id".to_owned(),
                "meeting_access".into(),
                "meeting_url".into(),
            ]);
        }
        let sealed = base.iter().chain(&delta).any(|k| !omit_delta.contains(k));
        let mut omit_base = omit_delta.clone();
        omit_base.extend(delta);
        Ok(Some(Self {
            data: json!({"id":id,"starts_at":start,"ends_at":end,"config":config}),
            order: (at, id, position),
            omit_base,
            omit_delta,
            sealed,
        }))
    }
    fn envelope(self) -> Value {
        json!({"slot":self.data,"position":self.order.2,
             "omit_base":self.omit_base,"omit_delta":self.omit_delta})
    }
}

async fn save(db: &mut PgConnection, claim: &str) -> Result<()> {
    let mut slots = Vec::new();
    for row in bounded(sqlx::query(sql::CHECK).fetch_all(&mut *db).await?)? {
        if let Some(slot) = Slot::read(row)? {
            slots.push(slot);
        }
    }
    if slots.is_empty() {
        return Ok(());
    }
    slots.sort_unstable_by(|a, b| a.order.cmp(&b.order));
    let (query, payload) = if slots.iter().any(|s| s.sealed) {
        (
            sql::COPY,
            Value::Array(slots.into_iter().map(Slot::envelope).collect()),
        )
    } else {
        (
            sql::SAVE,
            Value::Array(slots.into_iter().map(|s| s.data).collect()),
        )
    };
    let saved = sqlx::query(query)
        .bind(claim)
        .bind(payload.to_string())
        .execute(db)
        .await?;
    if saved.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    Ok(())
}

pub(super) async fn capture(db: &mut PgConnection, claim: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.delivery_claim',$1::text::uuid::text,true)")
        .bind(claim)
        .execute(&mut *db)
        .await?;
    let run = sqlx::query_scalar::<_, Option<String>>(
        "select course_run_id::text from private.assignment_snapshot_claim",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Denied)?;
    if let Some(run) = run {
        authoring::lock_delivery(db, &run).await?;
        save(db, claim).await?;
    }
    sqlx::query("select set_config('luminovia.delivery_claim','',true)")
        .execute(db)
        .await?;
    Ok(())
}
