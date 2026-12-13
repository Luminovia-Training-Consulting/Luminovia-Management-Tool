use super::{Failure, Import, PgConnection, Result, Row, id, stamp};
use std::collections::{BTreeMap, BTreeSet};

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
    if !cv && !exempt {
        return Err(MISSING);
    }
    let rows=sqlx::query("select id::text,parent_contract_id::text,effective_from::text,expires_at::text,status,revoked_at is not null as revoked
        from private.import_contracts where user_id=$1::text::uuid order by version desc limit 4097")
        .bind(teacher).fetch_all(&mut *db).await?;
    if rows.len() > 4096 {
        return Err(MISSING);
    }
    let mut parents = BTreeMap::new();
    let mut chosen = None;
    for row in rows {
        let key: String = row.try_get("id")?;
        if chosen.is_none() && stamp(row.try_get("effective_from")?)?.as_microsecond() <= first {
            let end = row
                .try_get::<Option<&str>, _>("expires_at")?
                .map(stamp)
                .transpose()?;
            chosen = Some((
                key.clone(),
                row.try_get::<&str, _>("status")? == "active"
                    && end.is_none_or(|t| t.as_microsecond() >= last),
            ));
        }
        parents.insert(
            key,
            (
                row.try_get::<Option<String>, _>("parent_contract_id")?,
                row.try_get::<bool, _>("revoked")?,
            ),
        );
    }
    // A revoked replacement or ancestor cannot reactivate a superseded contract.
    let unavailable = || if exempt { Ok(None) } else { Err(MISSING) };
    let Some((contract, true)) = chosen else {
        return unavailable();
    };
    let mut current = Some(&contract);
    let mut visited = BTreeSet::new();
    while let Some(key) = current {
        if !visited.insert(key) {
            return unavailable();
        }
        let Some((parent, false)) = parents.get(key) else {
            return unavailable();
        };
        current = parent.as_ref();
    }
    Ok(Some(contract))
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
            let plans=sqlx::query("select state,audience,selection_ends_at::text,
                exists(select from private.import_invitees where job_id=$1::text::uuid and lecturer_id=$2::text::uuid) as invited
                from private.import_plans where job_id=$1::text::uuid")
                .bind(job).bind(teacher).fetch_all(&mut *db).await?;
            for p in plans {
                if !matches!(p.try_get::<&str, _>("state")?, "active" | "expired") {
                    continue;
                }
                let open = p
                    .try_get::<Option<&str>, _>("selection_ends_at")?
                    .map(stamp)
                    .transpose()?
                    .is_some_and(|t| t.as_microsecond() > now);
                let audience = p.try_get::<&str, _>("audience")?;
                if (audience == "selected" || audience == "priority" && open)
                    && !(open && p.try_get::<bool, _>("invited")?)
                {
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
