//! Defer publication effects until the last plan operation. A later assignment
//! may fill a newly published job. Preview, rollback and cancellation discard
//! the request-local queue without an outbox write.
use super::{ReadError, notice_policy, offer_mail, period::utc};
use jiff::Timestamp;
use sqlx::PgConnection;
use std::{cell::RefCell, collections::BTreeMap, future::Future};

type Result<T> = std::result::Result<T, ReadError>;
type Pending = BTreeMap<String, bool>;
tokio::task_local! { static PLAN: RefCell<Pending>; }

pub(super) async fn collect<T>(work: impl Future<Output = Result<T>>) -> Result<(T, Pending)> {
    PLAN.scope(RefCell::new(Pending::new()), async {
        let data = work.await?;
        let queue = PLAN.with(|p| p.take());
        Ok((data, queue))
    })
    .await
}

pub(super) async fn arm(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.publication_source','signed-job-v1',true)")
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn finish(
    db: &mut PgConnection,
    job: &str,
    published: bool,
    initial: bool,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.publication_source','',true)")
        .execute(&mut *db)
        .await?;
    if !published {
        return Ok(());
    }
    if PLAN
        .try_with(|pending| {
            let mut map = pending.borrow_mut();
            *map.entry(job.to_owned()).or_default() |= initial;
        })
        .is_ok()
    {
        return Ok(());
    }
    emit(db, job, initial).await
}

pub(super) async fn flush(db: &mut PgConnection, pending: Pending) -> Result<()> {
    for (job, initial) in pending {
        emit(db, &job, initial).await?;
    }
    Ok(())
}

async fn emit(db: &mut PgConnection, job: &str, initial: bool) -> Result<()> {
    sqlx::query("select set_config('luminovia.published_job',$1::text::uuid::text,true)")
        .bind(job)
        .execute(&mut *db)
        .await?;
    let (state, reopened): (String, bool) = sqlx::query_as(
        "select status,cancelled
         from private.notification_published_jobs where job_id=$1::text::uuid",
    )
    .bind(job)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Denied)?;
    if state == "published" {
        // A single eligibility pass enforces complete future dates, deadline,
        // capacity and account-specific constraints.
        let kind = if reopened {
            "job_reopened"
        } else {
            "job_matching"
        };
        let ids = notice_policy::recipients(db, "published", kind, job, &[]).await?;
        // Existing rows retain their identity and receive one new occurrence
        // per transaction. A concurrent insert can win the conflict.
        for page in ids.chunks(512) {
            sqlx::query("insert into private.published_notices(user_id,kind,resource_id) select unnest($1::text[]::uuid[]),$2,$3::text::uuid on conflict (user_id,kind,resource_id) do nothing")
                    .bind(page).bind(kind).bind(job).execute(&mut *db).await?;
            sqlx::query("update private.published_notices set read_at=null,created_at=$4::text::timestamptz where user_id=any($1::text[]::uuid[]) and kind=$2 and resource_id=$3::text::uuid and created_at<transaction_timestamp()")
                    .bind(page).bind(kind).bind(job).bind(utc(Timestamp::now())).execute(&mut *db).await?;
        }
        notice_policy::finish(db).await?;
        if initial {
            offer_mail::publish(db, job).await?;
        }
    }
    sqlx::query("select set_config('luminovia.published_job','',true)")
        .execute(db)
        .await?;
    Ok(())
}
