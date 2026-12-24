//! Quiet hours for mail are independent of the in-app attention schedule.
use super::*;
use jiff::tz::TimeZone;
mod dao;
pub(crate) mod devices;
pub(super) mod reminders;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeliveryPreferencesPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    email_enabled: bool,
    #[serde(deserialize_with = "nullable")]
    quiet_start: Option<String>,
    #[serde(deserialize_with = "nullable")]
    quiet_end: Option<String>,
    time_zone: String,
}
fn nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
struct Mail {
    email: bool,
    verified: bool,
    start: Option<String>,
    end: Option<String>,
    zone: String,
    version: i32,
}
impl Mail {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        let r = crate::invoice_repository::projection_dao::notice_delivery_options()
            .row_optional(db)
            .await?
            .ok_or(ReadError::Denied)?;
        let version: i32 = r.try_get("version")?;
        let time = |column: &str| -> Result<Option<String>> {
            r.try_get::<Option<&str>, _>(column)?
                .map(|t| t.get(..5).map(str::to_owned).ok_or(INVALID))
                .transpose()
        };
        Ok(Self {
            // The self-service view admits only operational users internally.
            email: crate::invoice_repository::mail_worker::email_enabled(
                r.try_get("email_enabled")?,
                Some(version),
                r.try_get::<&str, _>("edition")? == "internal",
            ),
            start: time("quiet_start")?,
            end: time("quiet_end")?,
            zone: r.try_get("time_zone")?,
            verified: r.try_get("verified")?,
            version,
        })
    }
}
pub(super) async fn preferences(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let p = Mail::load(db).await?;
    Ok(
        json!({"email_enabled":p.email,"quiet_start":p.start,"quiet_end":p.end,"time_zone":p.zone,"version":p.version}),
    )
}
pub(super) async fn save(db: &mut PgConnection, p: SaveDeliveryInput) -> Result<Value> {
    let version = p.p_expected_version;
    let Settings {
        email_enabled,
        quiet_start,
        quiet_end,
        time_zone,
    } = p.p_payload;
    match (&quiet_start, &quiet_end) {
        (None, None) => (),
        (Some(a), Some(b)) if attention::minute(a)? != attention::minute(b)? => (),
        _ => return Err(BAD),
    }
    if TimeZone::get(&time_zone).is_err() {
        return Err(BAD);
    }
    let edition: String = crate::invoice_repository::projection_dao::notice_actor_by_edition()
        .scalar_one(&mut *db)
        .await?;
    if edition != "internal" {
        crate::invoice_repository::row_dao::notice_write_identity()
            .required(&mut *db)
            .await?;
    }
    let result = dao::save(
        db,
        Settings {
            email_enabled,
            quiet_start,
            quiet_end,
            time_zone,
        },
        version,
        version.checked_add(1).ok_or(BAD)?,
        utc(Timestamp::now()),
    )
    .await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    preferences(db, Empty {}).await
}
