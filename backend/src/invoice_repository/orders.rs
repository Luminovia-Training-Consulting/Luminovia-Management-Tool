//! Transactional customer receipts. Select one active client account from
//! the agreed organisation. A mismatched link never triggers an email.
use super::{
    ReadError,
    period::{bounded, stamp},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
pub(super) mod recorded;

type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn begin(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.order_receipts','rust-v1',true)")
        .execute(db)
        .await?;
    Ok(())
}
async fn event(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.order_event',$1,true),set_config('luminovia.order_receipts','',true)").bind(key).execute(db).await?;
    Ok(())
}
pub(super) async fn revision(
    db: &mut PgConnection,
    key: &str,
    payload: &Value,
    job: Option<&str>,
) -> Result<()> {
    event(db, key).await?;
    let status = if job.is_some() {
        "published"
    } else {
        "submitted"
    };
    let snapshot =
        json!({"payload":payload,"status":status,"job_id":job,"brief":null,"brief_version":0});
    sqlx::query("insert into private.order_revisions(request_id,actor_id,event,snapshot) values($1::text::uuid,auth.uid(),$2,$3::text::jsonb)")
 .bind(key).bind(status).bind(snapshot.to_string()).execute(&mut *db).await?;
    if job.is_none() {
        let (org,actor):(String,String)=sqlx::query_as("select organisation_id::text,requested_by::text from private.order_request where id=$1::text::uuid").bind(key).fetch_one(&mut *db).await?;
        send(db, &org, Some(&actor), key, true).await?;
    }
    Ok(())
}

pub(super) async fn confirmed(db: &mut PgConnection, key: &str) -> Result<()> {
    event(db, key).await?;
    let rows = bounded(
        sqlx::query_as::<_, (Option<String>, Option<String>)>(
            "select organisation_id::text,requested_by::text from private.order_request
 union all select organisation_id::text,null from private.order_commission
 union all select organisation_id::text,null from private.order_course limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    let companies = rows
        .iter()
        .filter_map(|(org, _)| org.as_deref())
        .collect::<BTreeSet<_>>();
    if companies.len() != 1 {
        return Ok(());
    }
    let requester = rows.iter().find_map(|(_, who)| who.as_deref());
    send(
        db,
        companies.first().ok_or(ReadError::Invalid)?,
        requester,
        key,
        false,
    )
    .await
}

fn valid(email: &str) -> bool {
    if email.chars().count() > 254
        || email
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<> ,;".contains(c))
    {
        return false;
    }
    let Some((local, host)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !host.contains('@')
        && host.len() > 2
        && host.as_bytes()[1..host.len() - 1].contains(&b'.')
}
async fn recipient(db: &mut PgConnection, actor: Option<&str>) -> Result<Option<String>> {
    let preferred = sqlx::query_scalar::<_, Option<String>>(
        "select contact_id::text from private.order_settings",
    )
    .fetch_optional(&mut *db)
    .await?;
    // Explicitly clearing the contact disables the implicit default.
    let target = match preferred {
        Some(configured) => configured,
        None => {
            super::ordered_rows::newest_id(
                db,
                sqlx::query("select id::text,created_at::text from private.order_contacts"),
            )
            .await?
        }
    };
    let contact = if let Some(id) = target {
        sqlx::query_scalar::<_, Option<String>>(
            "select email from private.order_contacts where id=$1::text::uuid",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .flatten()
        .map(|email| email.to_lowercase())
    } else {
        None
    };
    let mut choice = None;
    for r in bounded(sqlx::query("select a.user_id::text,a.created_at::text,e.email::text from private.order_accounts a join private.order_addresses e on e.id=a.user_id limit 50001").fetch_all(db).await?)?{
 let who:String=r.try_get("user_id")?;
 let Some(email)=r.try_get::<Option<&str>,_>("email")?.filter(|s|valid(s)) else{continue};
 let rank=(actor!=Some(who.as_str()),contact.as_ref().is_some_and(|s|*s!=email.to_lowercase()),stamp(r.try_get("created_at")?)?,who);
 if choice.as_ref().is_none_or(|old|rank<*old){choice=Some(rank)}
 }
    Ok(choice.map(|(_, _, _, id)| id))
}
async fn send(
    db: &mut PgConnection,
    org: &str,
    requester: Option<&str>,
    key: &str,
    submitted: bool,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.order_company',$1,true)")
        .bind(org)
        .execute(&mut *db)
        .await?;
    let Some(user) = recipient(db, requester).await? else {
        return Ok(());
    };
    let kind = if submitted {
        "customer_order_submitted"
    } else {
        "customer_order_lecturer_confirmed"
    };
    // A previous receipt can belong to another account. Roll back this
    // notice on conflict without granting DELETE on any notification.
    sqlx::query("savepoint order_receipt_attempt")
        .execute(&mut *db)
        .await?;
    let inserted=sqlx::query_as::<_,(String,String)>("insert into private.order_notices(user_id,kind,resource_id) values($1::text::uuid,$2,$3::text::uuid) on conflict do nothing returning id::text,created_at::text")
        .bind(user).bind(kind).bind(key).fetch_optional(&mut *db).await?;
    if let Some((notice, at)) = inserted {
        let saved=sqlx::query("insert into private.order_records(notification_id,organisation_id,request_id,claim_id) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::uuid) on conflict do nothing")
            .bind(&notice).bind(org).bind(submitted.then_some(key)).bind((!submitted).then_some(key)).execute(&mut *db).await?;
        if saved.rows_affected() == 0 {
            sqlx::query("rollback to savepoint order_receipt_attempt")
                .execute(&mut *db)
                .await?;
        } else {
            let allowed = super::consent_effects::Source::Orders
                .select(db, kind, std::slice::from_ref(&notice), &[])
                .await?;
            if !allowed.email.is_empty() {
                sqlx::query("insert into private.order_mail(notification_id,occurrence_at) values($1::text::uuid,$2::text::timestamptz)").bind(notice).bind(at).execute(&mut *db).await?;
            }
            super::consent_effects::finish(db).await?;
        }
    }
    sqlx::query("release savepoint order_receipt_attempt")
        .execute(db)
        .await?;
    Ok(())
}
