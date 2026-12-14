//! Course start clock. This login cannot execute the earlier background RPC.
mod provision;
pub(crate) use provision::emit;

use super::{
    Connection, Duration, PgConnectOptions, PgConnection, Result, SignedDuration, Timestamp, env,
    refused, timestamp,
};
use sqlx::Row;

const LOGIN: &str = "luminovia_alerts";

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
    let (ready, clock): (bool, String) =
        sqlx::query_as("select ready,transaction_timestamp()::text from portal_alerts.identity")
            .fetch_one(&mut *db)
            .await?;
    if !ready {
        return Err(refused());
    }
    let now = timestamp(&clock)?;
    let slot = now.as_second().div_euclid(60);
    if slot.rem_euclid(10) != 0 {
        return Ok(None);
    }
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
        where not exists(select from portal_alerts.policies p where p.course_run_id=r.id)
        order by w.starts_at,r.id limit 50 for share of r skip locked on conflict do nothing",
    )
    .execute(&mut *db)
    .await?;
    let mut candidates = Vec::new();
    for row in sqlx::query(
        "select w.id::text,w.starts_at::text,w.preparation_deadline::text,
        p.checked_at::text,p.version from portal_alerts.windowed w join portal_alerts.policies p
        on p.course_run_id=w.id limit 50001",
    )
    .fetch_all(&mut *db)
    .await?
    {
        if candidates.len() == 50000 {
            return Err(refused());
        }
        let start = timestamp(row.try_get(1)?)?;
        let mut deadline = start
            .checked_sub(SignedDuration::from_hours(24))
            .map_err(|_| refused())?;
        if let Some(raw) = row.try_get::<Option<&str>, _>(2)? {
            deadline = deadline.min(timestamp(raw)?);
        }
        let checked = row
            .try_get::<Option<&str>, _>(3)?
            .map(timestamp)
            .transpose()?;
        candidates.push((
            checked,
            deadline,
            row.try_get::<String, _>(0)?,
            row.try_get::<i32, _>(4)?,
        ));
    }
    candidates.sort_unstable();
    let mut sent = 0;
    for (_, deadline, run, version) in candidates.into_iter().take(50) {
        if send(db, &run, version, deadline, now).await? {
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
    now: Timestamp,
) -> Result<bool> {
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
    sqlx::query("select set_config('luminovia.alert_target',$1,true)")
        .bind(run)
        .execute(&mut *db)
        .await?;
    if sqlx::query(
        "update portal_alerts.policies set checked_at=now() where course_run_id=$1::text::uuid",
    )
    .bind(run)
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
    let (first,chosen,alternate):(Option<String>,Option<String>,Option<String>)=sqlx::query_as(
        "select (select id::text from portal_alerts.staff order by id limit 1),
         (select id::text from portal_alerts.staff where id=$1::text::uuid),
         (select id::text from portal_alerts.staff where id is distinct from $2::text::uuid order by id limit 1)")
        .bind(preferred).bind(owner.as_deref()).fetch_one(&mut *db).await?;
    let Some(recipient) = chosen.or(alternate).or(first) else {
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
