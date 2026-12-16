use super::*;
use luminovia_backend::invoice_repository::scheduled::{Audience, OrderedSlots};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Claims {
    pub(super) total: usize,
    pub(super) confirmed: usize,
}

pub(super) async fn claims(db: &mut PgConnection) -> Result<Claims> {
    let mut counts = Claims::default();
    dao::statuses(db, |status| {
        counts.total += 1;
        if counts.total > 50000 {
            return Err(refused());
        }
        if status == "confirmed" {
            counts.confirmed += 1;
        }
        Ok(())
    })
    .await?;
    Ok(counts)
}

// An opening needs one eligible invitee. When a priority window expires,
// stream all eligible recipients in deterministic pages and keep notice
// preferences and downstream outbox triggers intact.
pub(super) async fn recipients(db: &mut PgConnection, id: &str, opening: bool) -> Result<bool> {
    let Some(offer) = job::dao::offer(db).await? else {
        return Ok(false);
    };
    let slots = dao::slots(db).await?;
    let slots = OrderedSlots::new(slots).map_err(|_| refused())?;
    let Some((start, _)) = slots.period() else {
        return Ok(false);
    };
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
        dao::topics(db).await?
    };
    if topics.len() > 50000 {
        return Err(refused());
    }
    let audience = Audience::new(&offer, &slots, topics).map_err(|_| refused())?;
    let mut cursor: Option<String> = None;
    loop {
        let people = dao::people(db, cursor.as_deref()).await?;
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
            let facts = dao::contracts(db, &needs_contract).await?;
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
            let data = dao::credentials(db, &keys).await?;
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
            dao::notify(db, id, notify).await?;
        }
        if ids.len() < 100 {
            break;
        }
        cursor = ids.last().cloned();
    }
    Ok(false)
}
