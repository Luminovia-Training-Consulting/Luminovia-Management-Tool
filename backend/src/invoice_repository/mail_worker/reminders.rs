//! The dedicated worker keeps the ordinary notification queue triggers.
//! One read-only snapshot covers all accounts claimed for this batch.
use super::super::InvoiceRepository;
use super::*;

const MAIL: &str = "select user_id::text from private.relay_reminder_email
 where last_reminder_scan_at is null or last_reminder_scan_at<=$2::text::timestamptz
 order by last_reminder_scan_at nulls first,user_id limit $1 for update skip locked";
const PUSH:&str="select p.user_id::text from private.relay_reminder_push p
 cross join lateral (select d.last_reminder_scan_at from private.relay_reminder_devices d where d.user_id=p.user_id
 and (d.last_reminder_scan_at is null or d.last_reminder_scan_at<=$2::text::timestamptz)
 order by d.last_reminder_scan_at nulls first,d.id limit 1) oldest
 order by oldest.last_reminder_scan_at nulls first,p.user_id limit $1 for update of p skip locked";
const CLAIM:&str="with locked as (select id from private.relay_reminder_devices where user_id=any($1::text[]::uuid[])
 and (last_reminder_scan_at is null or last_reminder_scan_at<=$2::text::timestamptz)
 order by user_id,id for update skip locked)
 update private.relay_reminder_devices set last_reminder_scan_at=now() where id in(select id from locked) returning user_id::text";
const SOURCES:&str="(select 'session_reminder' as kind,id::text from private.notice_upcoming s
 where starts_at>$1::text::timestamptz and starts_at<=$2::text::timestamptz order by s.starts_at,s.id limit 200)
 union all (select 'contract_expiring',id::text from private.notice_agreements c
 where status='active' and revoked_at is null and effective_from<=$1::text::timestamptz
 and expires_at>$1::text::timestamptz and expires_at<=$3::text::timestamptz order by c.expires_at,c.id limit 200)
 union all (select 'task_due',id::text from private.work_visible t where assignee_id=auth.uid() and state in ('open','doing')
 and due_at between $4::text::timestamptz and $2::text::timestamptz order by t.due_at,t.id limit 500)
 union all (select 'qualification_expiring',id::text from private.notice_topics l where valid_until>$1::text::timestamptz and
 valid_until<=$3::text::timestamptz order by l.valid_until,l.id limit 100)";

pub(super) async fn refresh(
    db: &mut PgConnection,
    installation: &str,
    reader: &InvoiceRepository,
    limit: i32,
    push: bool,
) -> Result<u64> {
    if !scope(
        db,
        installation,
        if push {
            "refresh_push"
        } else {
            "refresh_email"
        },
        None,
        None,
    )
    .await?
    {
        return Err(DENIED);
    }
    if !(1..=100).contains(&limit) {
        return Err(BAD);
    }
    let at: String = sqlx::query_scalar("select now()::text")
        .fetch_one(&mut *db)
        .await?;
    let reference = super::super::period::stamp(&at)?;
    let stale = after(reference, -900)?;
    let mut users: Vec<String> = sqlx::query_scalar(if push { PUSH } else { MAIL })
        .bind(limit)
        .bind(&stale)
        .fetch_all(&mut *db)
        .await?;
    if push && !users.is_empty() {
        users = sqlx::query_scalar(CLAIM)
            .bind(&users)
            .bind(&stale)
            .fetch_all(&mut *db)
            .await?;
        users.sort_unstable();
        users.dedup();
    }
    let Some(first) = users.first() else {
        return Ok(0);
    };
    let next_day = after(reference, 86400)?;
    let next_month = after(reference, 30 * 86400)?;
    let last_week = after(reference, -7 * 86400)?;
    let mut read = recipient::as_recipient(db, reader, first).await?;
    let mut count = 0;
    for user in &users {
        if user != first {
            sqlx::query("select set_config('request.jwt.claims',$1,true)")
                .bind(json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string())
                .execute(&mut *read)
                .await?;
        }
        let rows: Vec<(String, String)> = sqlx::query_as(SOURCES)
            .bind(&at)
            .bind(&next_day)
            .bind(&next_month)
            .bind(&last_week)
            .fetch_all(&mut *read)
            .await?;
        if !rows.is_empty() {
            let (kinds, ids): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
            count+=sqlx::query("insert into private.relay_reminder_insert(user_id,kind,resource_id)
 select $1::text::uuid,r.kind,r.id::uuid from unnest($2::text[],$3::text[]) as r(kind,id) on conflict do nothing")
 .bind(user).bind(kinds).bind(ids).execute(&mut *db).await?.rows_affected();
        }
    }
    read.commit().await?;
    if !push {
        sqlx::query("update private.relay_reminder_email set last_reminder_scan_at=now() where user_id=any($1::text[]::uuid[])").bind(users).execute(db).await?;
    }
    Ok(count)
}
