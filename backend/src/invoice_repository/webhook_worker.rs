//! Private egress queue, addressed by the registered organisation and alias.
//! The caller supplies neither a network URL nor the event to sign.
use super::{
    ReadError, arguments, parse_uuid_bytes,
    period::{stamp, utc},
};
use hmac::{Hmac, Mac};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::{PgConnection, Row, postgres::PgRow};
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Destinations {
    p_destinations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    p_id: String,
    p_token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    p_id: String,
    p_token: String,
    p_result: String,
}

fn destinations(input: Destinations) -> Result<(Vec<String>, Vec<String>)> {
    if !(1..=100).contains(&input.p_destinations.len()) {
        return Err(BAD);
    }
    input
        .p_destinations
        .into_iter()
        .map(|name| {
            let (company, alias) = name.split_once('/').ok_or(BAD)?;
            parse_uuid_bytes(company).map_err(|_| BAD)?;
            if company.bytes().any(|c| c.is_ascii_uppercase())
                || alias.len() > 40
                || !alias.starts_with(|c: char| c.is_ascii_lowercase())
                || !alias
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(BAD);
            }
            Ok((company.to_owned(), alias.to_owned()))
        })
        .collect::<Result<Vec<_>>>()
        .map(|items| items.into_iter().unzip())
}

fn text<'a>(r: &'a PgRow, col: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(col)?)
}
fn flag(r: &PgRow, col: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(col)? == Some(true))
}
fn time(r: &PgRow, col: &str) -> Result<Option<Timestamp>> {
    text(r, col)?.map(stamp).transpose()
}
fn alias(r: &PgRow) -> Result<String> {
    Ok(format!(
        "{}/{}",
        r.try_get::<&str, _>("company")?,
        r.try_get::<&str, _>("destination")?
    ))
}

// Both lease and prepare run this over fresh facts. Revocation, expiry,
// downgrade or reassignment between those calls suppresses the signing key.
fn allowed(r: &PgRow, now: Timestamp) -> Result<bool> {
    let internal = text(r, "edition")? == Some("internal");
    let accounting = flag(r, "accounting")?;
    if flag(r, "revoked")?
        || !flag(r, "issuer_active")?
        || r.try_get::<i32, _>("integration_version")? != r.try_get::<i32, _>("key_version")?
        || time(r, "expiry")?.is_none_or(|t| t <= now)
    {
        return Ok(false);
    }
    let premium = r.try_get::<Option<i32>, _>("premium_version")?;
    let release = text(r, "academy_release_commit")?;
    if internal {
        if text(r, "purpose")? != Some("course-index") || !flag(r, "issuer_staff")? {
            return Ok(false);
        }
        if accounting {
            return Ok(flag(r, "accounting_staff")?
                && flag(r, "accounting_read")?
                && flag(r, "invoice_linked")?);
        }
        if release.is_some() {
            return Ok(false);
        }
        if let Some(version) = premium {
            let epoch = r
                .try_get::<Option<i32>, _>("webhook_access_epoch")?
                .or(r.try_get("version")?);
            if epoch != Some(version)
                || !flag(r, "platform_lms")?
                || !flag(r, "premium_enabled")?
                || !flag(r, "activation")?
            {
                return Ok(false);
            }
        }
    } else {
        if accounting
            || premium.is_some()
            || !flag(r, "academy_admin")?
            || !flag(r, "confirmed")?
            || text(r, "purpose")? != Some("academy-webhook")
            || release.is_none()
            || release != text(r, "release_commit")?
            || release != text(r, "licensed_release")?
            || time(r, "start")?.is_none_or(|t| t > now)
            || time(r, "end_at")?.is_none_or(|t| t <= now)
        {
            return Ok(false);
        }
        if matches!(
            text(r, "event_type")?,
            Some("course.exam_published" | "course.completion_changed")
        ) {
            let modules = serde_json::from_str::<Value>(text(r, "parts")?.ok_or(INVALID)?)
                .map_err(|_| INVALID)?;
            if !super::capabilities::full_licence(&modules) {
                return Ok(false);
            }
        }
    }
    Ok(text(r, "invoice")?.is_none() && flag(r, "run_linked")? && flag(r, "published")?)
}

const FACTS:&str="select organisation_id::text company,destination,integration_version,key_version,purpose,
      (subscription_revoked is not null or key_revoked is not null or organisation_archived is not null) revoked,
      expires_at::text expiry,issuer_active,issuer_staff,academy_admin,email_confirmed_at is not null confirmed,
      accounting_issuer is not null accounting,accounting_read,accounting_staff,linked_invoice is not null invoice_linked,
      linked_run is not null and run_archived is null run_linked,published,edition,platform_lms,premium_enabled,activation,
      version,webhook_access_epoch,premium_version,release_commit,licensed_release,academy_release_commit,modules::text parts,
      starts_at::text start,licence_end::text end_at,event_id::text,event_type,invoice_id::text invoice,course_id::text course,
      occurred_at::text occurrence,id::text delivery,available_at::text ready, attempts
   from private.webhook_facts";

fn after(now: Timestamp, seconds: i64) -> Result<String> {
    now.checked_add(SignedDuration::from_secs(seconds))
        .map(utc)
        .map_err(|_| INVALID)
}
async fn lease(db: &mut PgConnection, args: Destinations, now: Timestamp) -> Result<Value> {
    let (companies, aliases) = destinations(args)?;
    let expiry = after(now, -30 * 86400)?;
    sqlx::query("select set_config('luminovia.webhook_expiry',$1,true)")
        .bind(&expiry)
        .execute(&mut *db)
        .await?;
    sqlx::query("delete from private.webhook_stale where id in
       (select id from private.webhook_queue where occurred_at<$1::text::timestamptz order by occurred_at,id limit 200 for update skip locked)")
        .bind(expiry).execute(&mut *db).await?;
    let earliest = after(now, -86400)?;
    let mut cursor: Option<(String, String)> = None;
    let query=format!("{FACTS} where available_at<=$1::text::timestamptz and occurred_at>=$2::text::timestamptz and attempts<5
      and (organisation_id,destination) in(select * from unnest($3::text[]::uuid[],$4::text[]))
      and ($5::text is null or (available_at,id)>($5::text::timestamptz,$6::text::uuid))
      order by available_at,id limit 64");
    loop {
        let page = sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(utc(now))
            .bind(&earliest)
            .bind(&companies)
            .bind(&aliases)
            .bind(cursor.as_ref().map(|c| &c.0))
            .bind(cursor.as_ref().map(|c| &c.1))
            .fetch_all(&mut *db)
            .await?;
        for r in &page {
            if !allowed(r, now)? {
                continue;
            }
            let id = r.try_get::<&str, _>("delivery")?;
            let attempts = r.try_get::<i32, _>("attempts")?;
            if !(0..5).contains(&attempts) {
                return Err(INVALID);
            }
            let token = super::request_keys::fresh()?;
            let row=sqlx::query("update private.webhook_queue set lease_token=$2::text::uuid,attempts=$3,available_at=$4::text::timestamptz
             where id=(select id from private.webhook_queue where id=$1::text::uuid and attempts=$5
               and state='pending' and available_at<=$6::text::timestamptz for update skip locked)")
                .bind(id).bind(&token).bind(attempts+1).bind(after(Timestamp::now(),60)?).bind(attempts).bind(utc(now))
                .execute(&mut *db).await?;
            if row.rows_affected() == 1 {
                return Ok(json!({"id":id,"token":token,"destination":alias(r)?}));
            }
        }
        let Some(last) = page.last().filter(|_| page.len() == 64) else {
            return Ok(Value::Null);
        };
        cursor = Some((last.try_get("ready")?, last.try_get("delivery")?));
    }
}

fn ids(id: &str, key: &str) -> Result<()> {
    for s in [id, key] {
        parse_uuid_bytes(s).map_err(|_| BAD)?;
    }
    Ok(())
}
// Keep the subscription key inside the trusted worker. The HTTPS relay
// sends this exact byte sequence and cannot sign a different payload.
fn signed_delivery(
    destination: String,
    event: Value,
    secret: &str,
    now: Timestamp,
) -> Result<Value> {
    if secret.len() != 64 || !secret.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(INVALID);
    }
    let mut key = Zeroizing::new([0u8; 32]);
    for (byte, pair) in key.iter_mut().zip(secret.as_bytes().chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).map_err(|_| INVALID)?, 16)
            .map_err(|_| INVALID)?;
    }
    let timestamp = now.as_second().to_string();
    let body = serde_json::to_string(&event).map_err(|_| INVALID)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_ref()).map_err(|_| INVALID)?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body.as_bytes());
    let signature = format!("v1={:x}", mac.finalize().into_bytes());
    Ok(json!({
        "destination": destination,
        "body": body,
        "event_id": event["id"],
        "timestamp": timestamp,
        "signature": signature,
    }))
}

async fn prepare(db: &mut PgConnection, p: Reference) -> Result<Value> {
    ids(&p.p_id, &p.p_token)?;
    sqlx::query("select set_config('luminovia.webhook_id',$1,true),set_config('luminovia.webhook_lease',$2,true)")
        .bind(&p.p_id).bind(&p.p_token).execute(&mut *db).await?;
    let source =
        format!("select * from ({FACTS}) f join private.webhook_secret k on k.id=f.delivery::uuid");
    let Some(r) = sqlx::query(sqlx::AssertSqlSafe(source))
        .fetch_optional(db)
        .await?
    else {
        return Ok(Value::Null);
    };
    if !allowed(&r, Timestamp::now())? {
        return Ok(Value::Null);
    }
    let mut event = json!({"id":text(&r,"event_id")?.ok_or(INVALID)?,"type":text(&r,"event_type")?.ok_or(INVALID)?,
        "version":1,"occurred_at":utc(time(&r,"occurrence")?.ok_or(INVALID)?)});
    if let Some(invoice) = text(&r, "invoice")? {
        event["invoice_id"] = json!(invoice)
    } else {
        event["course_id"] = json!(text(&r, "course")?.ok_or(INVALID)?)
    }
    signed_delivery(
        alias(&r)?,
        event,
        text(&r, "signing_secret")?.ok_or(INVALID)?,
        Timestamp::now(),
    )
}

async fn finish(db: &mut PgConnection, p: Finish) -> Result<Value> {
    ids(&p.p_id, &p.p_token)?;
    if !matches!(
        p.p_result.as_str(),
        "retry" | "failed" | "delivered" | "cancelled"
    ) {
        return Err(BAD);
    }
    let observed = utc(Timestamp::now());
    let Some(attempts)=sqlx::query_scalar::<_,i32>("select attempts from private.webhook_queue
        where id=$1::text::uuid and lease_token=$2::text::uuid and state='pending' and available_at>$3::text::timestamptz for update")
        .bind(&p.p_id).bind(&p.p_token).bind(observed).fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
    if !(1..=5).contains(&attempts) {
        return Err(INVALID);
    }
    let state = match p.p_result.as_str() {
        "retry" if attempts < 5 => "pending",
        "retry" => "failed",
        value => value,
    };
    let now = Timestamp::now();
    let action = (state != "pending").then(|| format!("webhook.delivery_{state}"));
    sqlx::query(super::delivery_activity::WEBHOOK)
        .bind(p.p_id)
        .bind(p.p_token)
        .bind(state)
        .bind(after(now, 60_i64 << attempts)?)
        .bind(
            action
                .as_ref()
                .map(|_| super::request_keys::fresh())
                .transpose()?,
        )
        .bind(action)
        .bind(utc(now))
        .execute(db)
        .await?;
    Ok(Value::Null)
}

pub async fn execute(
    db: &mut PgConnection,
    installation: &str,
    name: &str,
    body: &[u8],
) -> Result<Value> {
    sqlx::query("select set_config('luminovia.webhook_installation',$1,true)")
        .bind(installation)
        .execute(&mut *db)
        .await?;
    match name {
        "lease_company_course_webhook" => {
            lease(db, arguments(body).ok_or(BAD)?, Timestamp::now()).await
        }
        "prepare_company_course_webhook" => prepare(db, arguments(body).ok_or(BAD)?).await,
        "finish_company_course_webhook" => finish(db, arguments(body).ok_or(BAD)?).await,
        _ => Err(ReadError::Denied),
    }
}
