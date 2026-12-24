use super::{BAD, Preset, ReadError, Result, audit, components, instant, parse, text};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    pub(super) name: String,
    pub(super) currency: String,
    pub(super) configuration: Value,
    pub(super) base_rate: Option<String>,
    pub(super) rate_unit: Option<String>,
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
use super::presets_dao as dao;
pub(super) async fn apply(db: &mut PgConnection, p: Preset) -> Result<Value> {
    let client =
        crate::invoice_repository::projection_dao::pricing_clients_for_id(&p.p_organisation_id)
            .scalar_optional::<String>(&mut *db)
            .await?
            .ok_or(BAD)?;
    if p.p_action == "list" {
        let rows = dao::list(db, &client).await?;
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
    let row = if let Some(id) = p.p_preset_id {
        let version = p.p_expected_revision.ok_or(ReadError::Conflict)?;
        let next = version.checked_add(1).ok_or(ReadError::Conflict)?;
        let draft = if archive {
            None
        } else {
            Some(Draft::new(p.p_payload.ok_or(BAD)?)?)
        };
        dao::update(db, &client, &id, version, next, draft)
            .await?
            .ok_or(ReadError::Conflict)?
    } else {
        if archive || p.p_expected_revision != Some(0) {
            return Err(BAD);
        }
        let d = Draft::new(p.p_payload.ok_or(BAD)?)?;
        dao::insert(db, &client, d).await?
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
