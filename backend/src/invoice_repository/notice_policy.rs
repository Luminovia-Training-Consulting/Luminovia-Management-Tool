//! Inbox opt-outs are applied before INSERT, including the conflict branch.
//! Existing explicit UPDATEs, mandatory receipts and channel-level consent
//! have separate semantics. Never reuse this as an authorization decision.
use super::{
    ReadError,
    contracts::{Prerequisites, coverage},
    exchange::publication::Dates,
    period::bounded,
    pricing::quote::Offer,
    subject::{Areas, Profile},
};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, ReadError>;

/// The same mapping drives recipient selection, the scoped reader grants
/// and the optional-notice trigger boundary. A reader never fetches both
/// preference fields to decide which one to honor.
#[derive(Clone, Copy)]
pub enum LearningPreference {
    Chat,
    JobUpdates,
}

impl LearningPreference {
    pub const ALL: [Self; 2] = [Self::Chat, Self::JobUpdates];

    pub fn kinds(self) -> &'static [&'static str] {
        match self {
            Self::Chat => &["course_question", "course_answer"],
            Self::JobUpdates => &[
                "course_preparation_updated",
                "course_resource_shared",
                "course_quiz_published",
            ],
        }
    }

    pub fn column(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::JobUpdates => "job_updates",
        }
    }

    fn for_kind(kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.kinds().contains(&kind))
    }
}

pub(super) fn optional(kind: &str) -> bool {
    matches!(
        kind,
        "chat_message" | "forum_reply" | "job_matching" | "job_reopened"
    ) || LearningPreference::for_kind(kind).is_some()
}

fn preference_query(origin: &str, kind: &str) -> Result<&'static str> {
    match (origin, kind) {
        ("forum", "forum_reply") => {
            Ok("select user_id::text,enabled from private.np_forum limit 50001")
        }
        ("learning", kind) => match LearningPreference::for_kind(kind) {
            Some(LearningPreference::Chat) => {
                Ok("select user_id::text,enabled from private.np_learning_chat limit 50001")
            }
            Some(LearningPreference::JobUpdates) => {
                Ok("select user_id::text,enabled from private.np_learning_job_updates limit 50001")
            }
            None => Err(ReadError::Invalid),
        },
        _ => Err(ReadError::Invalid),
    }
}

/// Chat opt-in applies to every recipient. Only a newly recorded,
/// explicitly permitted mention may override a room mute.
pub(super) async fn chat(
    db: &mut PgConnection,
    resource: &str,
    mentions: Option<&[&str]>,
) -> Result<Vec<String>> {
    select(db, "chat", "chat_message", resource, &[], mentions).await
}

pub(super) async fn recipients(
    db: &mut PgConnection,
    origin: &str,
    kind: &str,
    resource: &str,
    targets: &[String],
) -> Result<Vec<String>> {
    select(db, origin, kind, resource, targets, None).await
}
async fn select(
    db: &mut PgConnection,
    origin: &str,
    kind: &str,
    resource: &str,
    targets: &[String],
    mentions: Option<&[&str]>,
) -> Result<Vec<String>> {
    sqlx::query("select set_config('luminovia.filter_origin',$1,true),set_config('luminovia.filter_kind',$2,true),
        set_config('luminovia.filter_resource',$3::text::uuid::text,true),set_config('luminovia.filter_targets',$4,true),
        set_config('luminovia.filter_selected','',true),set_config('luminovia.filter_stage','select',true)")
        .bind(origin).bind(kind).bind(resource).bind(targets.join(",")).execute(&mut *db).await?;
    let mut selected = if matches!(
        kind,
        "job_reopened" | "job_matching" | "course_offer_published"
    ) {
        matching(db, resource, kind == "course_offer_published").await?
    } else if origin == "chat" && kind == "chat_message" {
        let members=bounded(sqlx::query_as::<_,(String,Option<bool>,bool,Option<bool>)>(
          "select user_id::text,enabled,muted,explicit_mention from private.np_chat limit 50001")
          .fetch_all(&mut *db).await?)?;
        let mentions = mentions.map(|ids| {
            ids.iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
        });
        members
            .into_iter()
            .filter_map(|(id, enabled, muted, explicit)| {
                let include = match &mentions {
                    None => !muted,
                    Some(list) => list.contains(id.as_str()) && (!muted || explicit == Some(true)),
                };
                (enabled == Some(true) && include).then_some(id)
            })
            .collect()
    } else {
        let query = preference_query(origin, kind)?;
        let rows = sqlx::query_as::<_, (String, Option<bool>)>(query)
            .fetch_all(&mut *db)
            .await?;
        bounded(rows)?
            .into_iter()
            .filter_map(|(id, enabled)| (enabled == Some(true)).then_some(id))
            .collect()
    };
    // A user may qualify through several paths. Lock and deliver once in
    // canonical UUID order, including for chat, learning and forum events.
    selected.sort_unstable();
    selected.dedup();
    sqlx::query("select set_config('luminovia.filter_stage','insert',true),set_config('luminovia.filter_selected',$1,true)")
        .bind(selected.join(",")).execute(db).await?;
    Ok(selected)
}
pub(super) async fn finish(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.filter_stage','',true),set_config('luminovia.filter_targets','',true),
        set_config('luminovia.filter_selected','',true),set_config('luminovia.filter_kind','',true),
        set_config('luminovia.filter_origin','',true),set_config('luminovia.filter_resource','',true)").execute(db).await?;
    Ok(())
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
fn flag(row: &PgRow, name: &str) -> Result<bool> {
    Ok(row.try_get::<Option<bool>, _>(name)? == Some(true))
}
async fn matching(db: &mut PgConnection, key: &str, course: bool) -> Result<Vec<String>> {
    let job=sqlx::query("select id::text,status::text,created_by::text,capacity::integer,course_run_id::text,
        company_internal,own_lecturers_only,claim_deadline::text,audience_state,audience,selection_ends_at::text,
        time_zone,delivery_type,rate_unit,amount::text,total_amount::text,currency,pricing_mode,
        gross_amount::text,gross_total_amount::text,regular_percent::text,senior_percent::text,platform_percent_override::text,
        platform_share_fixed_total::text,platform_share_per_teaching_day::text,training_components::text from private.np_job where id=$1::text::uuid")
        .bind(key).fetch_optional(&mut *db).await?.ok_or(ReadError::Denied)?;
    if text(&job, "status")? != Some("published") {
        return Ok(vec![]);
    }
    let run = text(&job, "course_run_id")?.is_some();
    if course && !run {
        return Ok(vec![]);
    }
    let slots = bounded(
        sqlx::query(
            "select id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode
        from private.np_slots limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    let crate::invoice_repository::scheduled::OrderedSlots { rows: slots, times } =
        crate::invoice_repository::scheduled::OrderedSlots::new(slots)?;
    let Some(dates) = Dates::new(&times) else {
        return Ok(vec![]);
    };
    let end = Timestamp::from_microsecond(dates.last).map_err(|_| ReadError::Invalid)?;
    let now = jiff::Timestamp::now();
    let selection = super::audience::Audience::at(
        text(&job, "audience_state")?,
        text(&job, "audience")?,
        text(&job, "selection_ends_at")?,
        now,
    )?;
    // Existing assignees may still receive a restricted announcement.
    // Only an open course announcement ignores both selection and capacity.
    let confirmed = if course && matches!(selection, super::audience::Audience::Open) {
        Vec::new()
    } else {
        bounded(
            sqlx::query_scalar::<_, String>(
                "select lecturer_id::text from private.np_confirmed limit 50001",
            )
            .fetch_all(&mut *db)
            .await?,
        )?
    };
    let open = |instant: Timestamp| -> Result<bool> {
        Ok(dates.first > instant.as_microsecond()
            && super::vacancies::before_deadline(text(&job, "claim_deadline")?, instant)?)
    };
    if !course
        && (!open(now)? || i64::from(job.try_get::<i32, _>("capacity")?) <= confirmed.len() as i64)
    {
        return Ok(vec![]);
    }
    let confirmed: BTreeSet<_> = confirmed.into_iter().collect();
    let company = run && (flag(&job, "company_internal")? || flag(&job, "own_lecturers_only")?);
    // A course offer announcement is intentionally broader than an invitation
    // to claim a free slot. It does not depend on pay, dates or availability.
    let offer = if course {
        None
    } else {
        Some(Offer::from_times(&job, &slots, &times)?)
    };
    let mut candidates = Vec::new();
    for row in bounded(sqlx::query("select id::text,job_updates,member,direct,invited,blocked,
       senior,mode,percent::text,daily_rate::text,currency,exempt,cv,teaching_language,languages,required,qualifications,evidence
       from private.np_people limit 50001").fetch_all(&mut *db).await?)?{
        let user:&str=row.try_get("id")?;
        let accepted=confirmed.contains(user);
        if !flag(&row,"job_updates")? || flag(&row,"blocked")?
            || (company && !flag(&row,"member")? && (course || !flag(&row,"direct")?))
            || (!accepted && !selection.allows(flag(&row,"invited")?))
            || (!course && (accepted || text(&job,"created_by")?==Some(user))) {continue}
        let requirements=if course {None} else {Some(Prerequisites::person(&row)?)};
        if requirements==Some(Prerequisites::MissingCv){continue}
        if let Some(o)=&offer && o.for_teacher(&row)?.is_none(){continue}
        candidates.push((user.to_owned(),row,requirements))
    }
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    // Only the order of anonymous lesson and person edges crosses this
    // boundary. Stream the guarded calendar once for all candidate pages.
    if !course {
        let ids = candidates
            .iter()
            .map(|(id, _, _)| id.as_str())
            .collect::<Vec<_>>();
        let unavailable = busy(db, &ids, &dates).await?;
        candidates.retain(|(id, _, _)| !unavailable.contains(id));
    }
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    // Preserve stable contract and credential batch boundaries.
    candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let required_topics = bounded(
        sqlx::query_scalar::<_, String>(
            "select topic_id::text from private.np_subjects limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut topics = BTreeMap::new();
    let mut active = BTreeSet::new();
    if !required_topics.is_empty() {
        for (id,parent,archived) in bounded(sqlx::query_as::<_,(String,Option<String>,bool)>("select id::text,parent_id::text,archived_at is not null from private.notice_taxonomy limit 50001")
            .fetch_all(&mut *db).await?)? {
            if !archived {active.insert(id.clone());}
            topics.insert(id,parent);
        }
    }
    let index = Areas::new(&topics);
    let required = required_topics
        .into_iter()
        .map(|t| index.get(&t))
        .collect::<BTreeSet<_>>();
    let mut selected = Vec::new();
    for chunk in candidates.chunks(256) {
        let needs_contract = chunk
            .iter()
            .filter_map(|(id, _, requirements)| {
                (*requirements == Some(Prerequisites::CheckContract)).then_some(id.as_str())
            })
            .collect::<Vec<_>>();
        let mut contracts = BTreeMap::<String, Vec<PgRow>>::new();
        if !needs_contract.is_empty() {
            for c in bounded(sqlx::query("select id::text,user_id::text,parent_contract_id::text,version as contract_version,status::text,
                effective_from::text,expires_at::text,revoked_at is not null revoked from private.np_contracts
                where user_id=any($1::text[]::uuid[]) limit 50001")
                .bind(&needs_contract).fetch_all(&mut *db).await?)?{
                contracts.entry(c.try_get("user_id")?).or_default().push(c);
            }
        }
        let mut eligible = Vec::new();
        let mut needs_credentials = Vec::new();
        for (id, person, requirements) in chunk {
            let id = id.as_str();
            if *requirements == Some(Prerequisites::CheckContract)
                && coverage(
                    contracts.get(id).map(Vec::as_slice).unwrap_or_default(),
                    dates.first,
                    dates.last,
                )?
                .is_none()
            {
                continue;
            }
            if !flag(person, "exempt")?
                && (!required.is_empty()
                    || person
                        .try_get::<Option<Vec<String>>, _>("qualifications")?
                        .is_some_and(|q| !q.is_empty()))
            {
                needs_credentials.push(id);
            }
            eligible.push((person, id));
        }
        let mut credentials = BTreeMap::<String, BTreeMap<String, PgRow>>::new();
        if !needs_credentials.is_empty() {
            for row in bounded(sqlx::query("select user_id::text,topic_id::text,verified,valid_until::text,evidence from private.np_credentials
                where user_id=any($1::text[]::uuid[]) limit 50001").bind(&needs_credentials).fetch_all(&mut *db).await?)?{
                credentials.entry(row.try_get("user_id")?).or_default().insert(row.try_get("topic_id")?,row);
            }
        }
        for (person, id) in eligible {
            let credentials = credentials.remove(id).unwrap_or_default();
            let areas = credentials
                .keys()
                .filter(|k| active.contains(*k))
                .map(|k| index.get(k))
                .collect();
            let profile = Profile::candidate(key, credentials, areas, &required);
            if profile.matches(key, person, end)? {
                selected.push(id.to_owned());
            }
        }
    }
    if !course {
        if !open(Timestamp::now())? {
            selected.clear();
        }
    }
    Ok(selected)
}
// A null person denotes a lesson. Sort closures before openings at equal
// times, so appointments immediately before or after class remain valid.
pub const CALENDAR_EDGES: &str = "select user_id::text,opening from private.np_calendar_edges where (user_id is null or user_id=any($1::text[]::uuid[])) order by boundary_at,opening";

async fn busy(db: &mut PgConnection, users: &[&str], dates: &Dates) -> Result<BTreeSet<String>> {
    // Bind only the envelope already computed from this job, local to the
    // transaction. The writer checks both endpoints against its scoped slots.
    let at = |us| {
        Timestamp::from_microsecond(us)
            .map(|t| t.to_string())
            .map_err(|_| ReadError::Invalid)
    };
    sqlx::query("select set_config('luminovia.notice_start',$1,true),set_config('luminovia.notice_end',$2,true)")
        .bind(at(dates.first)?).bind(at(dates.last)?).execute(&mut *db).await?;

    let mut result = BTreeSet::new();
    let mut pending = BTreeMap::<String, u64>::new();
    let mut active_slots = 0_u64;
    let mut saw_slot = false;
    let mut rows = sqlx::query(CALENDAR_EDGES).bind(users).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let opening: bool = row.try_get(1)?;
        let Some(id) = row.try_get::<Option<&str>, _>(0)? else {
            saw_slot = true;
            if opening {
                // Anyone still busy at the start of a lesson has a conflict.
                if !pending.is_empty() {
                    result.extend(std::mem::take(&mut pending).into_keys());
                }
                active_slots = active_slots.checked_add(1).ok_or(ReadError::TooLarge)?;
            } else {
                active_slots = active_slots.checked_sub(1).ok_or(ReadError::Invalid)?;
            }
            continue;
        };
        if result.contains(id) {
            continue;
        }
        if opening {
            if active_slots > 0 {
                result.insert(id.to_owned());
            } else {
                let count = pending.entry(id.to_owned()).or_default();
                *count = count.checked_add(1).ok_or(ReadError::TooLarge)?;
            }
        } else {
            let count = pending.get_mut(id).ok_or(ReadError::Invalid)?;
            *count -= 1;
            if *count == 0 {
                pending.remove(id);
            }
        }
    }
    if !saw_slot || active_slots != 0 || !pending.is_empty() {
        return Err(ReadError::Invalid);
    }
    Ok(result)
}
