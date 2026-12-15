//! Resolve revision numbers first, then read only the chosen terms from
//! independently scoped projections in this same repeatable-read snapshot.
use super::*;
use sqlx::postgres::PgRow;
use std::collections::BTreeMap;

pub(super) enum ScopeFor<'a> {
    OwnJobs { actor: &'a str, jobs: &'a [String] },
    Dashboard(&'a [&'a str]),
    Confirmation(&'a str),
}

pub(super) type Versions = BTreeMap<String, Option<i32>>;

pub(super) async fn latest(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Versions> {
    let query = match scope {
        ScopeFor::OwnJobs{actor,jobs} => sqlx::query(
            "select v.id::text,v.version from private.discovery_versions v join private.discovery_owned_index o on o.id=v.id
             where auth.uid()=$1::text::uuid and o.job_id=any($2::text[]::uuid[]) limit 50001"
        ).bind(actor).bind(jobs),
        ScopeFor::Dashboard(ids) => sqlx::query(
            "select v.id::text,v.version from private.discovery_versions v join private.discovery_owned_index o on o.id=v.id
             where o.id=any($1::text[]::uuid[]) limit 50001"
        ).bind(ids),
        ScopeFor::Confirmation(id) => sqlx::query(
            "select id::text,version from private.discovery_versions where id=$1::text::uuid limit 50001"
        ).bind(id),
    };
    let mut rows = query.fetch(db);
    let mut selected = Versions::new();
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        count += 1;
        if count > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let row = row?;
        let key: &str = row.try_get(0)?;
        let version: Option<i32> = row.try_get(1)?;
        // The left join supplies a single NULL for an unamended claim.
        if let Some(current) = selected.get_mut(key) {
            if current.is_none() || version.is_none() || *current == version {
                return Err(INVALID);
            }
            *current = (*current).max(version);
        } else {
            selected.insert(key.to_owned(), version);
            if selected.len() > 250 {
                return Err(INVALID);
            }
        }
    }
    Ok(selected)
}

pub(super) async fn amounts(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Vec<PgRow>> {
    let versions = latest(db, scope).await?;
    if versions.is_empty() {
        return Ok(vec![]);
    }
    let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
    let rows = sqlx::query(AMOUNTS)
        .bind(&keys)
        .bind(numbers)
        .fetch_all(db)
        .await?;
    if rows.len() != keys.len() {
        return Err(INVALID);
    }
    Ok(rows)
}

pub(super) fn total(row: &PgRow) -> Result<Value> {
    use super::super::{pricing::money, records::cents};
    let total = row
        .try_get::<Option<&str>, _>("revised")?
        .unwrap_or(row.try_get("total_amount")?);
    let currency = row
        .try_get::<Option<&str>, _>("revised_currency")?
        .unwrap_or(row.try_get("currency")?);
    Ok(json!({"total_amount":money(cents(total)?.into())?,"currency":currency}))
}

pub(super) const AMOUNTS: &str = "select a.id::text,a.job_id::text,a.title,a.company_internal,a.total_amount::text,a.currency,a.revised,a.revised_currency
         from unnest($1::text[]::uuid[],$2::integer[]) picked(id,version)
         join private.discovery_owned_amounts a on a.id=picked.id and a.version is not distinct from picked.version
         order by a.job_id,a.id limit 251";

pub(super) const OWN_DETAIL: &str = "select f.amount::text,f.total_amount::text,f.currency,f.terms,f.rate_unit,
        f.revised_amount,f.revised_total,f.revised_unit,f.revised_terms,f.revised_currency,c.terms_version,c.created_at::text
        from private.discovery_owned_index o join private.discovery_assignment c on c.id=o.id
        join private.discovery_revision_fee f on f.id=o.id
        where auth.uid()=$1::text::uuid and o.id=$2::text::uuid and f.version is not distinct from $3::integer";

pub(super) const CONFIRMATION: &str = "select c.status,c.created_at::text,c.amended::text,c.display_name,c.title,c.description,c.time_zone,c.delivery_type,
 c.accepted_title,c.accepted_scope,c.accepted_zone,c.accepted_mode,c.terms_version,c.contract_version,
 p.customer_name,p.revised,p.location,f.id is not null as fee_visible,
 f.amount::text,f.total_amount::text,f.currency,f.terms,f.rate_unit,f.revised_amount,f.revised_total,f.revised_unit,f.revised_terms,
 f.revised_currency,f.training_snapshot::text
 from private.discovery_revision_terms c
 left join private.discovery_revision_place p on p.id=c.id and p.version is not distinct from $2::integer
 left join private.discovery_revision_fee f on f.id=c.id and f.version is not distinct from $2::integer
 where c.id=$1::text::uuid and c.version is not distinct from $2::integer";

/// The reader permits revision payloads only in statements binding the
/// selected version. Version enumeration itself never returns signed terms.
pub fn revision_statements(view: &str) -> &'static [&'static str] {
    match view {
        "discovery_owned_amounts" => &[AMOUNTS],
        "discovery_revision_terms" | "discovery_revision_place" => &[CONFIRMATION],
        "discovery_revision_fee" => &[OWN_DETAIL, CONFIRMATION],
        _ => &[],
    }
}
