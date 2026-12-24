//! Course start clock. This login cannot execute the earlier background RPC.
mod dao;
mod projection_dao;
mod provision;
pub(crate) use provision::emit;

use super::{
    Connection, Duration, PgConnectOptions, PgConnection, Result, SignedDuration, Timestamp, env,
    refused, timestamp,
};

const BATCH: usize = 50;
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
        .parse::<luminovia_domain::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = luminovia_db::storage::options(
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
    let mut tx = super::TransactionProfile::Delivery
        .start(&mut conn, LOGIN)
        .await?;
    let db = &mut *tx;
    // Keep the Rust classification and database write policy on one clock.
    let (clock, last) = dao::acquire(db, installation).await?;
    let window = Window::new(timestamp(&clock)?)?;
    if last.is_none_or(|v| v >= slot) {
        return Ok(None);
    }
    // Acquire the course row before creating missing default responsibilities.
    dao::ensure_policies(db, &window).await?;
    // Keep the 50 oldest checks, breaking ties by deadline and run ID.
    // Avoid buffering all rows and sorting the entire seven-day window.
    let mut candidates = std::collections::BinaryHeap::with_capacity(BATCH + 1);
    dao::scan(db, |(run, start, preparation, checked, version)| {
        if let Some(deadline) = window.deadline(&start, preparation.as_deref())? {
            let checked = checked.as_deref().map(timestamp).transpose()?;
            candidates.push((checked, deadline, run, version));
            if candidates.len() > BATCH {
                candidates.pop();
            }
        }
        Ok(())
    })
    .await?;
    let mut sent = 0;
    for (_, deadline, run, version) in candidates.into_sorted_vec() {
        if send(db, &run, version, deadline, &window).await? {
            sent += 1;
        }
    }
    dao::advance(db, slot).await?;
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
    let Some((owner, backup)) = dao::lock_policy(db, run, version).await? else {
        return Ok(false);
    };
    // The scan runs at READ COMMITTED. A schedule or preparation setting
    // may have changed before we acquired both locks. Defer stale work
    // without advancing checked_at or rolling back unrelated deliveries.
    let Some((start, preparation, _)) = dao::target(db, run).await? else {
        return Ok(false);
    };
    if window.deadline(&start, preparation.as_deref())? != Some(deadline) {
        return Ok(false);
    }
    dao::mark_checked(db, run, now).await?;
    let overdue = deadline <= now;
    let stage = if overdue {
        "course_start_escalated"
    } else {
        "course_start_due"
    };
    if dao::alerted(db, run, deadline, stage).await?
        || luminovia_db::invoice_repository::course_start_ready(db, run, now)
            .await
            .map_err(|_| refused())?
    {
        return Ok(false);
    }
    let preferred = if overdue {
        backup.as_deref()
    } else {
        owner.as_deref()
    };
    // Two ordered candidates suffice to find a substitute distinct from
    // the owner. Include a preferred recipient outside that pair as well.
    let staff = dao::staff(db, preferred).await?;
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
    dao::notify(db, run, deadline, stage, recipient).await
}
