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
 update private.relay_reminder_devices set last_reminder_scan_at=$3::text::timestamptz where id in(select id from locked) returning user_id::text";
const SOURCES:&str="(select 'session_reminder' as kind,id::text from private.notice_upcoming s
 where starts_at>$1::text::timestamptz and starts_at<=$2::text::timestamptz order by s.starts_at,s.id limit 200)
 union all (select 'contract_expiring',id::text from private.notice_agreements c
 where status='active' and revoked_at is null and effective_from<=$1::text::timestamptz
 and expires_at>$1::text::timestamptz and expires_at<=$3::text::timestamptz order by c.expires_at,c.id limit 200)
 union all (select 'task_due',id::text from private.work_visible t where assignee_id=auth.uid() and state in ('open','doing')
 and due_at between $4::text::timestamptz and $2::text::timestamptz order by t.due_at,t.id limit 500)
 union all (select 'qualification_expiring',id::text from private.notice_topics l where valid_until>$1::text::timestamptz and
 valid_until<=$3::text::timestamptz order by l.valid_until,l.id limit 100)";

/// Keep the authorization snapshot per recipient, but batch writes on the
/// scoped worker connection. All three columns advance together.
#[derive(Default)]
struct PendingReminders {
    users: Vec<String>,
    kinds: Vec<String>,
    resources: Vec<String>,
}
impl PendingReminders {
    async fn flush(&mut self, db: &mut PgConnection) -> Result<u64> {
        if self.users.is_empty() {
            return Ok(0);
        }
        let result = sqlx::query(
            "insert into private.relay_reminder_insert(user_id,kind,resource_id)
             select r.recipient::uuid,r.kind,r.id::uuid
             from unnest($1::text[],$2::text[],$3::text[]) as r(recipient,kind,id)
             on conflict do nothing",
        )
        .bind(&self.users)
        .bind(&self.kinds)
        .bind(&self.resources)
        .execute(db)
        .await?;
        self.users.clear();
        self.kinds.clear();
        self.resources.clear();
        Ok(result.rows_affected())
    }
}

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
    let reference = super::super::period::calendar_precision(jiff::Timestamp::now())?;
    let at = super::super::period::utc(reference);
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
            .bind(&at)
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
    let mut pending = PendingReminders::default();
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
        for (kind, resource) in rows {
            pending.users.push(user.clone());
            pending.kinds.push(kind);
            pending.resources.push(resource);
            if pending.users.len() == 1024 {
                count += pending.flush(db).await?;
            }
        }
    }
    read.commit().await?;
    count += pending.flush(db).await?;
    if !push {
        sqlx::query("update private.relay_reminder_email set last_reminder_scan_at=$2::text::timestamptz where user_id=any($1::text[]::uuid[])").bind(users).bind(at).execute(db).await?;
    }
    Ok(count)
}
