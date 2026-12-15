use super::*;
use luminovia_backend::invoice_repository::scheduled::Audience;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Claims {
    pub(super) total: usize,
    pub(super) confirmed: usize,
}

pub(super) async fn claims(db: &mut PgConnection) -> Result<Claims> {
    let mut rows =
        sqlx::query("select status from portal_publication.claims limit 50001").fetch(db);
    let mut counts = Claims::default();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        counts.total += 1;
        if counts.total > 50000 {
            return Err(refused());
        }
        if row?.try_get::<&str, _>(0)? == "confirmed" {
            counts.confirmed += 1;
        }
    }
    Ok(counts)
}

// An opening needs one eligible invitee. When a priority window expires,
// stream all eligible recipients in deterministic pages and keep notice
// preferences and downstream outbox triggers intact.
pub(super) async fn recipients(db: &mut PgConnection, id: &str, opening: bool) -> Result<bool> {
    let Some(offer) = sqlx::query("select * from portal_publication.offer")
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(false);
    };
    let slots = sqlx::query(
        "select starts_at::text,ends_at::text,mode,overrides_enabled,override_mode
        from portal_publication.slots s order by s.starts_at,s.id limit 50001",
    )
    .fetch_all(&mut *db)
    .await?;
    let Some(first) = slots.first() else {
        return Ok(false);
    };
    if slots.len() > 50000 {
        return Err(refused());
    }
    let start = timestamp(first.try_get(0)?)?;
    let mut end = start;
    for row in &slots {
        end = end.max(timestamp(row.try_get(1)?)?)
    }
    let now = timestamp(offer.try_get("observed")?)?;
    if start <= now {
        return Ok(false);
    }
    if let Some(deadline) = offer.try_get::<Option<&str>, _>("deadline")?
        && timestamp(deadline)? <= now
    {
        return Ok(false);
    }
    let capacity = usize::try_from(offer.try_get::<i32, _>("capacity")?).map_err(|_| refused())?;
    if claims(db).await?.confirmed >= capacity {
        return Ok(false);
    }
    let topics = if opening {
        Vec::new()
    } else {
        sqlx::query_as("select id::text,parent_id::text,active,required from portal_publication.topics limit 50001")
        .fetch_all(&mut *db).await?
    };
    if topics.len() > 50000 {
        return Err(refused());
    }
    let audience = Audience::new(&offer, &slots, end, topics).map_err(|_| refused())?;
    let mut cursor: Option<String> = None;
    loop {
        let people=sqlx::query("select id::text,senior,mode,percent::text,daily_rate::text,currency,exempt,cv,
          languages,required,qualifications,evidence,teaching_language from portal_publication.candidates p
          where ($1::text is null or p.id>$1::text::uuid) order by p.id limit 100").bind(&cursor).fetch_all(&mut *db).await?;
        if people.is_empty() {
            break;
        }
        let ids = people
            .iter()
            .map(|p| p.try_get::<String, _>(0))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut contracts = HashMap::<String, Vec<_>>::with_capacity(ids.len());
        let mut needs_contract = Vec::with_capacity(ids.len());
        for (person, id) in people.iter().zip(&ids) {
            if !person.try_get::<bool, _>("exempt")? && person.try_get::<bool, _>("cv")? {
                needs_contract.push(id.as_str());
            }
        }
        if !needs_contract.is_empty() {
            let facts = sqlx::query(
                "select user_id::text,id::text,parent_contract_id::text,status::text,
             effective_from::text,expires_at::text,revoked from portal_publication.contract_facts
             where user_id=any($1::text[]::uuid[]) order by user_id,version desc limit 50001",
            )
            .bind(&needs_contract)
            .fetch_all(&mut *db)
            .await?;
            if facts.len() > 50000 {
                return Err(refused());
            }
            for row in facts {
                contracts.entry(row.try_get(0)?).or_default().push(row);
            }
        }
        let mut eligible = Vec::with_capacity(ids.len());
        for (person, key) in people.iter().zip(&ids) {
            if audience
                .can_take(
                    person,
                    contracts.get(key).map(Vec::as_slice).unwrap_or_default(),
                )
                .map_err(|_| refused())?
            {
                if opening {
                    return Ok(true);
                }
                eligible.push((person, key));
            }
        }
        let mut notify: Vec<&str> = Vec::new();
        if !eligible.is_empty() {
            let keys = eligible
                .iter()
                .map(|(_, key)| key.as_str())
                .collect::<Vec<_>>();
            let mut credentials = HashMap::<String, Vec<_>>::with_capacity(keys.len());
            let data=sqlx::query("select user_id::text,topic_id::text,verified,valid_until::text,evidence from portal_publication.credentials
              where user_id=any($1::text[]::uuid[]) limit 50001").bind(&keys).fetch_all(&mut *db).await?;
            if data.len() > 50000 {
                return Err(refused());
            }
            for row in data {
                credentials.entry(row.try_get(0)?).or_default().push(row);
            }
            for (person, key) in eligible {
                if audience
                    .recommended(person, credentials.remove(key).unwrap_or_default())
                    .map_err(|_| refused())?
                {
                    notify.push(key.as_str());
                }
            }
        }
        if !notify.is_empty() {
            sqlx::query("insert into portal_publication.notices(user_id,kind,resource_id)
               select recipient,'job_matching',$1::text::uuid from unnest($2::text[]::uuid[]) recipient on conflict do nothing")
               .bind(id).bind(notify).execute(&mut *db).await?;
        }
        if ids.len() < 100 {
            break;
        }
        cursor = ids.last().cloned();
    }
    Ok(false)
}
