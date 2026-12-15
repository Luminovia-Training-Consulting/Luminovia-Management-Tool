use super::super::super::contracts::{Prerequisites, coverage};
use super::{Failure, Import, PgConnection, Result, Row, id, stamp};

const BLOCKED: Failure = Failure::Ineligible("ineligible");
const MISSING: Failure = Failure::Ineligible("prerequisite_missing");
const CONFLICT: Failure = Failure::Ineligible("conflict");

async fn credentials(
    db: &mut PgConnection,
    teacher: &str,
    first: i64,
    last: i64,
) -> Result<Option<String>> {
    let (exempt, cv): (bool, bool) = sqlx::query_as(
        "select exists(select from private.import_exemptions where lecturer_id=$1::text::uuid),
        exists(select from private.import_cvs where owner_id=$1::text::uuid)",
    )
    .bind(teacher)
    .fetch_one(&mut *db)
    .await?;
    let requirements = Prerequisites::new(exempt, cv);
    if requirements == Prerequisites::MissingCv {
        return Err(MISSING);
    }
    let rows=sqlx::query("select id::text,parent_contract_id::text,version as contract_version,effective_from::text,expires_at::text,status,revoked_at is not null as revoked
        from private.import_contracts where user_id=$1::text::uuid limit 4097")
        .bind(teacher).fetch_all(&mut *db).await?;
    if rows.len() > 4096 {
        return Err(MISSING);
    }
    let contract = coverage(&rows, first, last)?;
    if !requirements.satisfied(contract.is_some()) {
        return Err(MISSING);
    }
    Ok(contract)
}
pub(super) fn instant(us: i64) -> Result<String> {
    Ok(jiff::Timestamp::from_microsecond(us)
        .map_err(|_| super::BAD)?
        .to_string())
}

impl Import {
    pub(super) async fn teacher(&self, db: &mut PgConnection) -> Result<String> {
        let assignee = &self.data.offer.assignee;
        let account = assignee.account_id.as_deref().map(id).transpose()?;
        let rows = sqlx::query_as::<_, (String, String)>(
            "select id::text,display_name from private.exchange_teachers
            where ($1::text is null or id=$1::text::uuid) order by id limit 50001",
        )
        .bind(account)
        .fetch_all(db)
        .await?;
        if rows.len() > 50000 {
            return Err(Failure::Storage(super::ReadError::TooLarge));
        }
        let mut found = rows
            .into_iter()
            .filter(|(_, name)| name.trim() == assignee.display_name.trim());
        match (found.next(), found.next()) {
            (Some((key, _)), None) => Ok(key),
            _ => Err(Failure::Invalid("course_json_assignee_unresolved")),
        }
    }

    pub(super) async fn eligible(
        &self,
        db: &mut PgConnection,
        teacher: &str,
        existing: Option<&str>,
        now: i64,
    ) -> Result<Option<String>> {
        let (blocked,on_roster):(bool,bool)=sqlx::query_as("select
            exists(select from private.exchange_blocks where organisation_id=$1::text::uuid and lecturer_id=$2::text::uuid),
            exists(select from private.exchange_roster where organisation_id=$1::text::uuid and lecturer_id=$2::text::uuid)")
            .bind(&self.company).bind(teacher).fetch_one(&mut *db).await?;
        if blocked || (!on_roster && self.data.offer.assignee.account_id.is_none()) {
            return Err(BLOCKED);
        }
        if let Some(job) = existing {
            let rejected: bool = sqlx::query_scalar(
                "select exists(select from private.import_rejected r join private.import_claims c
                on r.claim_id=c.id where c.job_id=$1::text::uuid and c.lecturer_id=$2::text::uuid)",
            )
            .bind(job)
            .bind(teacher)
            .fetch_one(&mut *db)
            .await?;
            if rejected {
                return Err(BLOCKED);
            }
            // One publication plan per job. Read the invitation in the same snapshot.
            let plan=sqlx::query("select state,audience,selection_ends_at::text,
                exists(select from private.import_invitees where job_id=$1::text::uuid and lecturer_id=$2::text::uuid) as invited
                from private.import_plans where job_id=$1::text::uuid")
                .bind(job).bind(teacher).fetch_optional(&mut *db).await?;
            if let Some(p) = plan {
                let selection = crate::invoice_repository::audience::Audience::at(
                    p.try_get("state")?,
                    p.try_get("audience")?,
                    p.try_get("selection_ends_at")?,
                    jiff::Timestamp::from_microsecond(now).map_err(|_| super::BAD)?,
                )?;
                if !selection.allows(p.try_get("invited")?) {
                    return Err(BLOCKED);
                }
            }
        }
        let start = self.slots[0].0;
        let end = self.slots.last().ok_or(super::BAD)?.1;
        let contract = match self.slots.iter().find(|(_, b)| *b > now) {
            Some((a, _)) => credentials(db, teacher, now.max(*a), end).await?,
            None => None,
        };
        // Query the bounding interval only once. The gaps between separate
        // sessions are free time, and back-to-back bookings are valid.
        let busy=sqlx::query_as::<_,(String,String,bool)>("select starts_at::text,ends_at::text,false from private.import_assignments
             where lecturer_id=$1::text::uuid and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz
             union all select starts_at::text,ends_at::text,false from private.import_unavailable
             where user_id=$1::text::uuid and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz
             union all select starts_at::text,ends_at::text,true from private.import_events
             where user_id=$1::text::uuid and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz limit 50001")
            .bind(teacher).bind(instant(start)?).bind(instant(end)?).fetch_all(&mut *db).await?;
        if busy.len() > 50000 {
            return Err(CONFLICT);
        }
        for (start, end, personal) in busy {
            let (a, b) = (
                stamp(&start)?.as_microsecond(),
                stamp(&end)?.as_microsecond(),
            );
            if self
                .slots
                .iter()
                .any(|&(s, e)| a < e && s < b && (!personal || (e > now && b > now)))
            {
                return Err(CONFLICT);
            }
        }
        Ok(contract)
    }
}
