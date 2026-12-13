use super::{
    BAD, LIMIT, Preset, ReadError, Result, audit, bounded, components, instant, parse, text,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    name: String,
    currency: String,
    configuration: Value,
    base_rate: Option<String>,
    rate_unit: Option<String>,
}
impl Draft {
    fn new(raw: Value) -> Result<Self> {
        if !raw.is_object() {
            return Err(BAD);
        }
        let mut d: Self = serde_json::from_value(raw).map_err(|_| BAD)?;
        d.name = d.name.trim().to_owned();
        if !(1..=120).contains(&d.name.chars().count())
            || !matches!(d.currency.as_str(), "EUR" | "AUD" | "USD" | "CHF")
        {
            return Err(BAD);
        }
        match (&d.base_rate, d.rate_unit.as_deref()) {
            (None, None) => {}
            (Some(rate), Some("per_day" | "per_hour" | "per_teaching_unit" | "fixed_total"))
                if components::decimal(rate, 2)? > 0 => {}
            _ => return Err(BAD),
        }
        components::preset(&d.configuration)?;
        Ok(d)
    }
}

fn render(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(r,"id")?,"name":text(r,"name")?,"currency":text(r,"currency")?,
        "revision":r.try_get::<i32,_>("revision")?,"rate_unit":r.try_get::<Option<&str>,_>("rate_unit")?,
        "base_rate":r.try_get::<Option<&str>,_>("base_rate")?,"configuration":parse(text(r,"configuration")?)?,
        "updated_at":instant(text(r,"updated_at")?)?,"archived_at":r.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?}),
    )
}
macro_rules! fields {()=>{"id::text,name,currency,revision,rate_unit,base_rate::text,configuration::text,updated_at::text,archived_at::text"}}
pub(super) async fn apply(db: &mut PgConnection, p: Preset) -> Result<Value> {
    let client = sqlx::query_scalar::<_, String>(
        "select id::text from private.pricing_clients where id=$1::text::uuid",
    )
    .bind(p.p_organisation_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    if p.p_action == "list" {
        let rows = bounded(
            sqlx::query(concat!(
                "select ",
                fields!(),
                " from private.pricing_presets where organisation_id=$1::text::uuid limit $2"
            ))
            .bind(client)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
        )?;
        let mut list = rows.iter().map(render).collect::<Result<Vec<_>>>()?;
        list.sort_by_cached_key(|r| {
            (
                r["name"].as_str().unwrap_or_default().to_lowercase(),
                r["id"].as_str().unwrap_or_default().to_owned(),
            )
        });
        return Ok(Value::Array(list));
    }
    let archive = p.p_action == "archive";
    let now = jiff::Timestamp::now().to_string();
    let row = if let Some(id) = p.p_preset_id {
        let version = p.p_expected_revision.ok_or(ReadError::Conflict)?;
        let next = version.checked_add(1).ok_or(ReadError::Conflict)?;
        macro_rules! filter {()=>{"where id=$1::text::uuid and organisation_id=$2::text::uuid and revision=$3 and archived_at is null"}}
        if archive{
            sqlx::query(concat!("update private.price_preset set revision=$4,updated_at=$5::text::timestamptz,archived_at=$5::text::timestamptz ",filter!()," returning ",fields!()))
                .bind(id).bind(&client).bind(version).bind(next).bind(now).fetch_optional(&mut *db).await?
        }else{
            let d=Draft::new(p.p_payload.ok_or(BAD)?)?;
            sqlx::query(concat!("update private.price_preset set revision=$4,updated_at=$5::text::timestamptz,
                name=$6,currency=$7,configuration=$8::text::jsonb,base_rate=$9::text::numeric,rate_unit=$10 ",filter!()," returning ",fields!()))
                .bind(id).bind(&client).bind(version).bind(next).bind(now).bind(d.name).bind(d.currency)
                .bind(d.configuration.to_string()).bind(d.base_rate).bind(d.rate_unit).fetch_optional(&mut *db).await?
        }.ok_or(ReadError::Conflict)?
    } else {
        if archive || p.p_expected_revision != Some(0) {
            return Err(BAD);
        }
        let d = Draft::new(p.p_payload.ok_or(BAD)?)?;
        sqlx::query(concat!("insert into private.price_preset(organisation_id,name,currency,configuration,base_rate,rate_unit)
            values($1::text::uuid,$2,$3,$4::text::jsonb,$5::text::numeric,$6) returning ",fields!()))
            .bind(&client).bind(d.name).bind(d.currency).bind(d.configuration.to_string()).bind(d.base_rate).bind(d.rate_unit)
            .fetch_one(&mut *db).await?
    };
    let event = if archive {
        "organisation.commercial_preset_archived"
    } else {
        "organisation.commercial_preset_saved"
    };
    audit(
        db,
        event,
        text(&row, "id")?,
        json!({"organisation_id":client,"revision":row.try_get::<i32,_>("revision")?}),
    )
    .await?;
    render(&row)
}
