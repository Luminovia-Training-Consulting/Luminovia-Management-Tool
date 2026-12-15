//! Course publication review. Determine eligibility independently of mail
//! preferences, qualification hints and the identity of the draft author.
use super::{
    super::{
        contracts::{Prerequisites, coverage},
        pricing::quote::Offer,
        scheduled::OrderedSlots,
    },
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Request {
    pub(in crate::invoice_repository) p_job_id: String,
}
fn string<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
async fn content(db: &mut PgConnection, job: &PgRow, key: &str) -> Result<bool> {
    if string(job, "creation_origin")? != Some("company") || job.try_get::<bool, _>("block")? {
        return Ok(true);
    }
    for field in ["description", "template_description", "syllabus"] {
        if string(job, field)?.is_some_and(|s| !s.trim().is_empty()) {
            return Ok(true);
        }
    }
    use super::super::publication_material::{Source, evidence};
    let found = evidence(db, Source::Review(key))
        .await?
        .ok_or(ReadError::TooLarge)?;
    Ok(found)
}
#[derive(Default)]
pub(in crate::invoice_repository) struct Staffing {
    pub(in crate::invoice_repository) confirmed: BTreeSet<String>,
    pub(in crate::invoice_repository) excluded: BTreeSet<String>,
    pub(in crate::invoice_repository) positions: usize,
}
impl Staffing {
    pub(in crate::invoice_repository) async fn load(
        db: &mut PgConnection,
        key: &str,
    ) -> Result<Self> {
        let mut state = Self::default();
        let claims=bounded(sqlx::query("select lecturer_id::text,status::text,decision::text,rejection_released_at is not null as released
            from private.publication_claims where job_id=$1::text::uuid limit $2")
            .bind(key).bind(LIMIT).fetch_all(db).await?)?;
        for c in claims {
            let id: String = c.try_get("lecturer_id")?;
            if string(&c, "status")? == Some("confirmed") {
                state.positions += 1;
                state.confirmed.insert(id);
            } else if string(&c, "decision")? == Some("rejected")
                && !c.try_get::<bool, _>("released")?
            {
                state.excluded.insert(id);
            }
        }
        Ok(state)
    }
    // A replacement may originate from an earlier replacement. Walk the
    // ancestry in batches and retain all applicable company restrictions.
    pub(in crate::invoice_repository) async fn restrictions(
        &mut self,
        db: &mut PgConnection,
        key: &str,
    ) -> Result<()> {
        let mut visited = BTreeSet::from([key.to_owned()]);
        let mut frontier = vec![key.to_owned()];
        while !frontier.is_empty() {
            let links = bounded(
                sqlx::query_as::<_, (String, String, String)>(
                    "select job_id::text,lecturer_id::text,source::text
                from private.publication_sources where job_id=any($1::text[]::uuid[]) limit $2",
                )
                .bind(frontier)
                .bind(LIMIT)
                .fetch_all(&mut *db)
                .await?,
            )?;
            frontier = Vec::new();
            for (job, person, source) in links {
                if job == key {
                    self.excluded.insert(person);
                }
                if visited.insert(source.clone()) {
                    frontier.push(source)
                }
            }
            if visited.len() > MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
        }
        let blocked=bounded(sqlx::query_scalar::<_,String>("select lecturer_id::text from private.publication_blocks
            where organisation_id in (select organisation_id from private.publication_links where job_id=$1::text::uuid
              union all select organisation_id from private.publication_companies where job_id=any($2::text[]::uuid[])) limit $3")
            .bind(key).bind(visited.into_iter().collect::<Vec<_>>()).bind(LIMIT).fetch_all(db).await?)?;
        self.excluded.extend(blocked);
        Ok(())
    }
}
pub(in crate::invoice_repository) struct Dates {
    ranges: Vec<(i64, i64)>,
    pub(in crate::invoice_repository) first: i64,
    pub(in crate::invoice_repository) last: i64,
}
impl Dates {
    pub(in crate::invoice_repository) fn new(times: &[(Timestamp, Timestamp)]) -> Option<Self> {
        let mut ranges = Vec::<(i64, i64)>::new();
        for &(start, end) in times {
            let (start, end) = (start.as_microsecond(), end.as_microsecond());
            if let Some((_, last)) = ranges.last_mut().filter(|(_, end)| *end >= start) {
                *last = (*last).max(end)
            } else {
                ranges.push((start, end))
            }
        }
        ranges
            .first()
            .zip(ranges.last())
            .map(|(a, b)| (a.0, b.1))
            .map(|(first, last)| Self {
                first,
                last,
                ranges,
            })
    }
    pub(in crate::invoice_repository) fn overlaps(&self, start: i64, end: i64) -> bool {
        let n = self.ranges.partition_point(|(_, b)| *b <= start);
        self.ranges.get(n).is_some_and(|(a, _)| *a < end)
    }
    pub(in crate::invoice_repository) async fn busy(
        &self,
        db: &mut PgConnection,
        candidates: &[String],
    ) -> Result<BTreeSet<String>> {
        let mut busy = BTreeSet::new();
        let first = Timestamp::from_microsecond(self.first).map_err(|_| BAD)?;
        let last = Timestamp::from_microsecond(self.last).map_err(|_| BAD)?;
        for chunk in candidates.chunks(256) {
            let rows=bounded(sqlx::query_as::<_,(String,String,String)>("select lecturer_id::text,starts_at::text,ends_at::text
                from private.publication_busy where lecturer_id=any($1::text[]::uuid[]) and starts_at<$2::text::timestamptz
                and ends_at>$3::text::timestamptz limit $4")
                .bind(chunk).bind(last.to_string()).bind(first.to_string()).bind(LIMIT).fetch_all(&mut *db).await?)?;

            for (teacher, a, b) in rows {
                if self.overlaps(stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond()) {
                    busy.insert(teacher);
                }
            }
        }
        Ok(busy)
    }

    pub(in crate::invoice_repository) async fn covered(
        &self,
        db: &mut PgConnection,
        ordinary: &[String],
    ) -> Result<BTreeMap<String, String>> {
        let mut active = BTreeMap::new();
        for chunk in ordinary.chunks(256) {
            let rows=bounded(sqlx::query("select user_id::text,id::text,parent_contract_id::text,version as contract_version,status::text,
                effective_from::text,expires_at::text,revoked_at is not null as revoked
                from private.publication_contracts where user_id=any($1::text[]::uuid[]) limit $2")
                .bind(chunk).bind(LIMIT).fetch_all(&mut *db).await?)?;
            let mut contracts = BTreeMap::<String, Vec<PgRow>>::new();
            for row in rows {
                contracts
                    .entry(row.try_get("user_id")?)
                    .or_default()
                    .push(row)
            }

            for (id, versions) in contracts {
                if let Some(contract) = coverage(&versions, self.first, self.last)? {
                    active.insert(id, contract);
                }
            }
        }
        Ok(active)
    }
    async fn eligible(
        &self,
        db: &mut PgConnection,
        people: &[PgRow],
        staff: &Staffing,
        company: bool,
        offer: &Offer<'_>,
    ) -> Result<bool> {
        for chunk in people.chunks(256) {
            let mut ordinary = Vec::new();
            let mut candidates = Vec::new();
            for p in chunk {
                let id: &str = p.try_get("id")?;
                if staff.confirmed.contains(id)
                    || staff.excluded.contains(id)
                    || (company && !p.try_get::<bool, _>("member")?)
                {
                    continue;
                }
                let requirements = Prerequisites::person(p)?;
                if requirements == Prerequisites::MissingCv || offer.for_teacher(p)?.is_none() {
                    continue;
                }
                if requirements == Prerequisites::Exempt {
                    candidates.push(id.to_owned())
                } else {
                    ordinary.push(id.to_owned())
                }
            }
            candidates.extend(self.covered(db, &ordinary).await?.into_keys());
            if !candidates.is_empty() && self.busy(db, &candidates).await?.len() < candidates.len()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
pub(in crate::invoice_repository) async fn schedule(
    db: &mut PgConnection,
    key: &str,
) -> Result<OrderedSlots> {
    let rows = sqlx::query(
        "select id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode
        from private.publication_slots where job_id=$1::text::uuid limit $2",
    )
    .bind(key)
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
    OrderedSlots::new(rows)
}

async fn draft(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    sqlx::query("select lifecycle_version::bigint,company_internal,own_lecturers_only,active_company::text,organisation_id::text,capacity::int,
        archived_at is not null as archived,claim_deadline::text,creation_origin::text,description,template_description,syllabus,
        building_block_id is not null or building_block_source_id is not null as block,
        time_zone,rate_unit::text,delivery_type::text,amount::text,total_amount::text,currency,pricing_mode::text,
        gross_amount::text,gross_total_amount::text,regular_percent::text,senior_percent::text,platform_percent_override::text,
        platform_share_fixed_total::text,platform_share_per_teaching_day::text,training_components::text
        from private.publication_drafts where id=$1::text::uuid")
        .bind(id).fetch_optional(db).await?.ok_or(BAD)
}

fn window_open(job: &PgRow, now: Timestamp) -> Result<bool> {
    Ok(!job.try_get::<bool, _>("archived")?
        && string(job, "claim_deadline")?
            .map(stamp)
            .transpose()?
            .is_none_or(|t| t > now))
}

async fn roster_ready(db: &mut PgConnection, job: &PgRow) -> Result<bool> {
    if !job.try_get::<bool, _>("company_internal")? {
        return Ok(true);
    }
    let Some(org) = string(job, "organisation_id")? else {
        return Ok(false);
    };
    if string(job, "active_company")?.is_none() {
        return Ok(false);
    }
    let member = sqlx::query(
        "select p.id from private.publication_people p
        join private.publication_roster r on r.lecturer_id=p.id
        where r.organisation_id=$1::text::uuid limit 1",
    )
    .bind(org)
    .fetch_optional(db)
    .await?;
    Ok(member.is_some())
}

// A staffed publication only consumes readiness. Do not fetch other teachers'
// contracts, calendar windows or compensation to build an unused preview.
pub(in crate::invoice_repository) async fn staffed_start(
    db: &mut PgConnection,
    key: &str,
    checked: Option<&OrderedSlots>,
) -> Result<Timestamp> {
    let job = draft(db, key).await?;
    if !content(db, &job, key).await? {
        return Err(BAD);
    }
    if !roster_ready(db, &job).await? {
        return Err(BAD);
    }
    let loaded;
    let slots = match checked {
        Some(slots) => slots,
        None => {
            loaded = schedule(db, key).await?;
            &loaded
        }
    };
    let first = slots.times.first().ok_or(BAD)?.0;
    let now = Timestamp::now();
    if first <= now || !window_open(&job, now)? {
        return Err(BAD);
    }
    Ok(first)
}

pub(in crate::invoice_repository) async fn preview(
    db: &mut PgConnection,
    args: Request,
) -> Result<Value> {
    parse_uuid_bytes(&args.p_job_id).map_err(|_| BAD)?;
    let id = args.p_job_id.to_ascii_lowercase();
    let job = draft(db, &id).await?;
    let internal = job.try_get::<bool, _>("company_internal")?;
    let company = internal || job.try_get::<bool, _>("own_lecturers_only")?;
    let material = content(db, &job, &id).await?;
    let mut staff = Staffing::load(db, &id).await?;
    let full = staff.positions >= job.try_get::<i32, _>("capacity")? as usize;
    let now = Timestamp::now();
    let mut ready = false;
    let mut eligible = false;
    if window_open(&job, now)? {
        let OrderedSlots { rows: slots, times } = schedule(db, &id).await?;
        if let Some(dates) = Dates::new(&times).filter(|s| s.first > now.as_microsecond()) {
            if full {
                ready = material && roster_ready(db, &job).await?;
            } else {
                let people=bounded(sqlx::query("select p.id::text,senior,mode::text,percent::text,daily_rate::text,currency,cv,exempt,
                r.lecturer_id is not null as member from private.publication_people p left join private.publication_roster r
                on r.lecturer_id=p.id and r.organisation_id=$1::text::uuid limit $2")
                .bind(string(&job,"organisation_id")?).bind(LIMIT).fetch_all(&mut *db).await?)?;
                ready = material
                    && (!internal
                        || (string(&job, "active_company")?.is_some()
                            && people.iter().any(|p| p.try_get("member").unwrap_or(false))));
                staff.restrictions(db, &id).await?;
                let offer = Offer::from_times(&job, &slots, &times)?;
                eligible = dates.eligible(db, &people, &staff, company, &offer).await?;
            }
        }
    }
    let mut output = json!({"version":job.try_get::<i64,_>("lifecycle_version")?,
        "audience":if company{"company"}else{"marketplace"},"billable":!internal,"eligible":eligible,"ready":ready});
    if !material {
        output["content_ready"] = json!(false)
    }
    if full {
        output["fully_staffed"] = json!(true)
    }
    Ok(output)
}
