//! Generate assignment facts from one snapshot. Finance data is independently
//! authorized and the hash covers exactly the facts available to this viewer.
use super::*;
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Confirmation {
    p_claim_id: String,
    #[serde(default)]
    p_render_lines: bool,
    p_render_locale: Option<String>,
}

fn optional<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
fn effective<'a>(row: &'a PgRow, key: &str, prior: &str) -> Result<&'a str> {
    Ok(optional(row, key)?.unwrap_or(row.try_get(prior)?))
}
pub(in crate::invoice_repository::jobs) fn accepted_fee(
    row: &PgRow,
    data: &mut Value,
) -> Result<()> {
    for (field, new) in [
        ("amount", "revised_amount"),
        ("total_amount", "revised_total"),
    ] {
        data[field] = money(cents(effective(row, new, field)?)?.into())?;
    }
    data["currency"] = json!(row.try_get::<&str, _>("currency")?);
    data["terms"] = json!(effective(row, "revised_terms", "terms")?);
    data["rate_unit"] = json!(effective(row, "revised_unit", "rate_unit")?);
    Ok(())
}
fn fees(row: &PgRow, data: &mut Value, amended: bool) -> Result<()> {
    accepted_fee(row, data)?;
    if amended {
        return Ok(());
    }
    let snapshot = optional(row, "training_snapshot")?
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or_default();
    data["paid_teaching_minutes"] = snapshot["paid_teaching_minutes"].clone();
    data["teaching_unit_minutes"] = snapshot["configuration"]["unit_minutes"].clone();
    let mut extras = vec![];
    if let Some(lines) = snapshot["components"].as_array() {
        for item in lines {
            let amount = match &item["lecturer_amount"] {
                Value::Number(n) => n.to_string(),
                Value::String(raw) => raw.clone(),
                Value::Null => continue,
                _ => return Err(INVALID),
            };
            if !amount.starts_with('-') && cents(&amount)? > 0 {
                extras.push(json!({"label":item["label"],"kind":item["kind"],"amount":amount}));
            }
        }
    }
    data["additional_compensation"] = Value::Array(extras);
    Ok(())
}
pub(in crate::invoice_repository::jobs) async fn confirmation(
    db: &mut PgConnection,
    p: Confirmation,
) -> Result<Value> {
    if p.p_render_locale
        .as_deref()
        .is_some_and(|locale| !p.p_render_lines || !matches!(locale, "de" | "en"))
    {
        return Err(crate::invoice_repository::ReadError::BadRequest);
    }
    let key = id(&p.p_claim_id)?;
    let r=sqlx::query("select c.status,c.created_at::text,c.amended::text,c.version,c.display_name,c.title,c.description,c.time_zone,c.delivery_type,
 c.accepted_title,c.accepted_scope,c.accepted_zone,c.accepted_mode,c.terms_version,c.contract_version,
 p.customer_name,p.revised,p.location from private.discovery_confirmation c left join private.discovery_confirmation_place p using(id)
 where c.id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let amended = r.try_get::<Option<i32>, _>("version")?;
    let mode = effective(&r, "accepted_mode", "delivery_type")?;
    let place = if matches!(mode, "onsite" | "hybrid") {
        optional(&r, "revised")?
            .or(optional(&r, "location")?)
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let mut sessions = vec![];
    let mut micros = 0i128;
    for row in bounded(sqlx::query("select starts_at::text,ends_at::text,released_at::text from private.discovery_confirmation_times s where claim_id=$1::text::uuid order by s.starts_at,s.id limit $2").bind(&key).bind(LIMIT).fetch_all(&mut *db).await?)?{
 let a=stamp(row.try_get(0)?)?;let b=stamp(row.try_get(1)?)?;
 let released=optional(&row,"released_at")?.map(instant).transpose()?;
 if released.is_none(){micros+=i128::from(b.as_microsecond())-i128::from(a.as_microsecond())}
 sessions.push(json!({"starts_at":utc(a),"ends_at":utc(b),"released_at":released}));
 }
    let minutes = if micros % 60_000_000 == 0 {
        json!(micros / 60_000_000)
    } else {
        json!(micros as f64 / 60_000_000.0)
    };
    let mut data = json!({"type":"assignment_confirmation","claim_id":key,"status":r.try_get::<&str,_>("status")?,
 "accepted_at":instant(r.try_get("created_at")?)?,"confirmed_at":instant(effective(&r,"amended","created_at")?)?,
 "assignment_version":amended.unwrap_or(0).checked_add(1).ok_or(INVALID)?,"lecturer_name":r.try_get::<&str,_>("display_name")?,
 "title":effective(&r,"accepted_title","title")?,"customer_name":optional(&r,"customer_name")?.unwrap_or_default(),
 "time_zone":effective(&r,"accepted_zone","time_zone")?,"delivery_type":mode,"physical_location":place,
 "instructions":Some(effective(&r,"accepted_scope","description")?).filter(|t|!t.is_empty()),"contract_version":r.try_get::<Option<i32>,_>("contract_version")?,
 "terms_version":r.try_get::<i32,_>("terms_version")?,"planned_minutes":minutes,"sessions":sessions,
 "amount":null,"total_amount":null,"currency":null,"rate_unit":null,"terms":null,
 "paid_teaching_minutes":null,"teaching_unit_minutes":null,"additional_compensation":null});
    if let Some(row)=sqlx::query("select amount::text,total_amount::text,currency,terms,rate_unit,revised_amount,revised_total,revised_unit,revised_terms,
 training_snapshot::text from private.discovery_confirmation_fee where id=$1::text::uuid").bind(key).fetch_optional(db).await?{
 fees(&row,&mut data,amended.is_some())?
 }
    let hash = format!("{:x}", Sha256::digest(canonical(&data).as_bytes()));
    let lines = p
        .p_render_lines
        .then(|| crate::document_lines::assignment(&data, &hash, p.p_render_locale.as_deref()));
    let mut result = json!({"hash":hash});
    result["data"] = data;
    if let Some(lines) = lines {
        result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    }
    Ok(result)
}
