//! A reminder and its selected deliveries commit together on the relay connection.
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
        let ids = sqlx::query_scalar::<_, String>(crate::reminder_sql::INSERT)
            .bind(&self.users)
            .bind(&self.kinds)
            .bind(&self.resources)
            .fetch_all(&mut *db)
            .await?;
        let count = ids.len() as u64;
        super::reminder_delivery::enqueue(db, &ids).await?;
        self.users.clear();
        self.kinds.clear();
        self.resources.clear();
        Ok(count)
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
    let window = crate::invoice_repository::reminder_sources::Window::new(reference)?;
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
        let rows = window.due(&mut read).await?;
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
