//! Quiet hours for mail are independent of the in-app attention schedule.
use super::*;
use jiff::tz::TimeZone;
pub(super) mod devices;
pub(super) mod reminders;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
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
        let r=sqlx::query("select email_enabled,quiet_start::text,quiet_end::text,time_zone,version,edition,verified
 from private.notice_delivery_options").fetch_optional(db).await?.ok_or(ReadError::Denied)?;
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
pub(super) async fn save(db: &mut PgConnection, p: Update<Settings>) -> Result<Value> {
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
    let edition: String = sqlx::query_scalar("select edition::text from private.notice_actor")
        .fetch_one(&mut *db)
        .await?;
    if edition != "internal" {
        sqlx::query("select singleton from private.notice_write_identity for share")
            .fetch_one(&mut *db)
            .await?;
    }
    let result=sqlx::query("update private.channel_write_delivery set email_enabled=$1,quiet_start=$2::text::time,
 quiet_end=$3::text::time,time_zone=$4,version=$5,updated_at=$6::text::timestamptz where version=$7")
 .bind(email_enabled).bind(quiet_start).bind(quiet_end).bind(time_zone).bind(version.checked_add(1).ok_or(BAD)?)
 .bind(utc(Timestamp::now())).bind(version).execute(&mut *db).await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    preferences(db, Empty {}).await
}
