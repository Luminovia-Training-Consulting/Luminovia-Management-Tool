//! Course start clock. This login cannot execute the earlier background RPC.
mod provision;
pub(crate) use provision::emit;

use super::{
    Connection, Duration, PgConnectOptions, PgConnection, Result, SignedDuration, Timestamp, env,
    refused, timestamp,
};

const LOGIN: &str = "luminovia_alerts";
const LOOKBACK: i64 = 24;
const HORIZON: i64 = 168;
const START_LEAD: i64 = 48;
const PREPARATION_LEAD: i64 = 24;

// Use one clock for discovery, locked revalidation and escalation. The
// database views independently restrict this login's write authority.
struct Window {
    now: Timestamp,
    earliest: Timestamp,
    latest: Timestamp,
    start_by: Timestamp,
    prepare_by: Timestamp,
}

impl Window {
    fn new(now: Timestamp) -> Result<Self> {
        let at = |hours| {
            now.checked_add(SignedDuration::from_hours(hours))
                .map_err(|_| refused())
        };
        Ok(Self {
            now,
            earliest: at(-LOOKBACK)?,
            latest: at(HORIZON)?,
            start_by: at(START_LEAD)?,
            prepare_by: at(PREPARATION_LEAD)?,
        })
    }

    fn deadline(&self, start: &str, preparation: Option<&str>) -> Result<Option<Timestamp>> {
        let start = timestamp(start)?;
        if !(self.earliest..=self.latest).contains(&start) {
            return Ok(None);
        }
        let preparation = preparation.map(timestamp).transpose()?;
        if start > self.start_by && preparation.is_none_or(|t| t > self.prepare_by) {
            return Ok(None);
        }
        let latest = start
            .checked_sub(SignedDuration::from_hours(PREPARATION_LEAD))
            .map_err(|_| refused())?;
        Ok(Some(preparation.map_or(latest, |t| t.min(latest))))
    }
}

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_ALERTS").as_deref() != Ok("starts-v1") {
        return Err("course alerts disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<luminovia_backend::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = crate::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_ALERTS_DB_PASSWORD_FILE"),
        ],
        "invalid alert database settings",
    )?;
    match tokio::time::timeout(Duration::from_secs(50), cycle(&options, &installation)).await {
        Ok(Ok(Some(n))) => println!("course-start-alerts {n}"),
        Ok(Ok(None)) => (),
        _ => return Err("course alert tick incomplete"),
    }
    Ok(())
}

async fn cycle(options: &PgConnectOptions, installation: &str) -> Result<Option<u32>> {
    let slot = Timestamp::now().as_second().div_euclid(60);
    if slot.rem_euclid(10) != 0 {
        return Ok(None);
    }
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = conn.begin().await?;
    let db = &mut *tx;
    for sql in [
        "set transaction isolation level read committed, read write",
        "set local search_path=''",
        "set local timezone='UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='2s'",
        "set local statement_timeout='20s'",
        "set local idle_in_transaction_session_timeout='10s'",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
    if !sqlx::query_scalar::<_, bool>(super::ROLE)
        .bind(LOGIN)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(refused());
    }
    sqlx::query("select set_config('luminovia.alert_installation',$1,true)")
        .bind(installation)
        .execute(&mut *db)
        .await?;
    sqlx::query("lock table portal_alerts.legacy in share mode nowait")
        .execute(&mut *db)
        .await?;
    // The alert write policy evaluates the deadline at this snapshot.
    // Keep the Rust classification aligned across a deadline boundary.
    let clock: String = sqlx::query_scalar(
        "select transaction_timestamp()::text from portal_alerts.identity where ready",
    )
    .fetch_one(&mut *db)
    .await?;
    let window = Window::new(timestamp(&clock)?)?;
    let last = sqlx::query_scalar::<_, i64>(
        "select last_slot from portal_alerts.cursor for update skip locked",
    )
    .fetch_optional(&mut *db)
    .await?;
    if last.is_none_or(|v| v >= slot) {
        return Ok(None);
    }
    // Acquire the course row before creating missing default responsibilities.
    sqlx::query(
        "insert into portal_alerts.policies(course_run_id)
        select r.id from portal_alerts.runs r join portal_alerts.windowed w on w.id=r.id
        where w.starts_at between $1::text::timestamptz and $2::text::timestamptz
        and (w.starts_at <= $3::text::timestamptz or w.preparation_deadline <= $4::text::timestamptz)
        and not exists(select from portal_alerts.policies p where p.course_run_id=r.id)
        order by w.starts_at,r.id limit 50 for share of r skip locked on conflict do nothing",
    )
    .bind(window.earliest.to_string()).bind(window.latest.to_string())
    .bind(window.start_by.to_string()).bind(window.prepare_by.to_string())
    .execute(&mut *db)
    .await?;
    // Keep the 50 oldest checks, breaking ties by deadline and run ID.
    // Avoid buffering all rows and sorting the entire seven-day window.
    const BATCH: usize = 50;
    let mut candidates = std::collections::BinaryHeap::with_capacity(BATCH + 1);
    {
        let mut rows = sqlx::query_as::<_, (String, String, Option<String>, Option<String>, i32)>(
            "select w.id::text,w.starts_at::text,w.preparation_deadline::text,
            p.checked_at::text,p.version from portal_alerts.windowed w join portal_alerts.policies p
            on p.course_run_id=w.id limit 50001",
        )
        .fetch(&mut *db);
        let mut count = 0;
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            count += 1;
            if count > 50000 {
                return Err(refused());
            }
            let (run, start, preparation, checked, version) = row?;
            let Some(deadline) = window.deadline(&start, preparation.as_deref())? else {
                continue;
            };
            let checked = checked.as_deref().map(timestamp).transpose()?;
            candidates.push((checked, deadline, run, version));
            if candidates.len() > BATCH {
                candidates.pop();
            }
        }
    }
    let mut sent = 0;
    for (_, deadline, run, version) in candidates.into_sorted_vec() {
        if send(db, &run, version, deadline, &window).await? {
            sent += 1;
        }
    }
    if sqlx::query("update portal_alerts.cursor set last_slot=$1")
        .bind(slot)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(refused());
    }
    tx.commit().await?;
    Ok(Some(sent))
}

async fn send(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    deadline: Timestamp,
    window: &Window,
) -> Result<bool> {
    let now = window.now;
    if sqlx::query(
        "select id from portal_alerts.runs where id=$1::text::uuid for share skip locked",
    )
    .bind(run)
    .fetch_optional(&mut *db)
    .await?
    .is_none()
    {
        return Ok(false);
    }
    let Some((owner, backup)) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "select responsible_user_id::text,backup_user_id::text from portal_alerts.policies
         where course_run_id=$1::text::uuid and version=$2 for update skip locked",
    )
    .bind(run)
    .bind(version)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(false);
    };
    // The scan runs at READ COMMITTED. A schedule or preparation setting
    // may have changed before we acquired both locks. Defer stale work
    // without advancing checked_at or rolling back unrelated deliveries.
    let Some((start, preparation, _)) = sqlx::query_as::<_, (String, Option<String>, String)>(
        "select starts_at::text, preparation_deadline::text,
                set_config('luminovia.alert_target',$1,true)
         from portal_alerts.windowed where id=$1::text::uuid",
    )
    .bind(run)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(false);
    };
    if window.deadline(&start, preparation.as_deref())? != Some(deadline) {
        return Ok(false);
    }
    if sqlx::query(
        "update portal_alerts.policies set checked_at=$2::text::timestamptz where course_run_id=$1::text::uuid",
    )
    .bind(run).bind(now.to_string())
    .execute(&mut *db)
    .await?
    .rows_affected()
        != 1
    {
        return Err(refused());
    }
    let overdue = deadline <= now;
    let stage = if overdue {
        "course_start_escalated"
    } else {
        "course_start_due"
    };
    let due = deadline.to_string();
    if sqlx::query("select id from portal_alerts.alerts where course_run_id=$1::text::uuid and deadline=$2::text::timestamptz and stage=$3")
        .bind(run).bind(&due).bind(stage).fetch_optional(&mut *db).await?.is_some()
        || luminovia_backend::invoice_repository::course_start_ready(db,run,now).await.map_err(|_|refused())? {
        return Ok(false);
    }
    let preferred = if overdue {
        backup.as_deref()
    } else {
        owner.as_deref()
    };
    // Two ordered candidates suffice to find a substitute distinct from
    // the owner. Include a preferred recipient outside that pair as well.
    let staff = sqlx::query_scalar::<_, String>(
        "select id::text from ((select id from portal_alerts.staff order by id limit 2)
           union select id from portal_alerts.staff where id=$1::text::uuid) s order by s.id",
    )
    .bind(preferred)
    .fetch_all(&mut *db)
    .await?;
    let Some(recipient) = preferred
        .filter(|id| staff.iter().any(|v| v == id))
        .or_else(|| {
            staff
                .iter()
                .map(String::as_str)
                .find(|id| Some(*id) != owner.as_deref())
        })
        .or_else(|| staff.first().map(String::as_str))
    else {
        return Ok(false);
    };
    let alert = sqlx::query_scalar::<_, String>(
        "insert into portal_alerts.alerts(course_run_id,deadline,stage)
        values($1::text::uuid,$2::text::timestamptz,$3) on conflict do nothing returning id::text",
    )
    .bind(run)
    .bind(due)
    .bind(stage)
    .fetch_optional(&mut *db)
    .await?;
    let Some(alert) = alert else {
        return Ok(false);
    };
    sqlx::query(
        "insert into portal_alerts.notices(user_id,kind,resource_id)
        values($1::text::uuid,$2,$3::text::uuid) on conflict do nothing",
    )
    .bind(recipient)
    .bind(stage)
    .bind(alert)
    .execute(db)
    .await?;
    Ok(true)
}
