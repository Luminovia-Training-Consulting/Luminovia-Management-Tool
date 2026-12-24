//! Inbox opt-outs are applied before INSERT, including the conflict branch.
//! Existing explicit UPDATEs, mandatory receipts and channel-level consent
//! have separate semantics. Never reuse this as an authorization decision.
use super::{
    ReadError,
    contracts::{Prerequisites, coverage},
    exchange::publication::Dates,
    pricing::quote::Offer,
    subject::{Areas, Profile},
};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

mod dao;
pub use dao::calendar_signature;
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
    local_context!(&mut *db,
        "filter_origin" => origin,"filter_kind" => kind, "filter_resource" => @identifier: resource,
        "filter_targets" => targets.join(","),"filter_selected" => "","filter_stage" => "select",
    )
    .await?;
    let mut selected = if matches!(
        kind,
        "job_reopened" | "job_matching" | "course_offer_published"
    ) {
        matching(db, resource, kind == "course_offer_published").await?
    } else if origin == "chat" && kind == "chat_message" {
        let members = dao::chat(db).await?;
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
        dao::preferences(db, origin, kind)
            .await?
            .into_iter()
            .filter_map(|(id, enabled)| (enabled == Some(true)).then_some(id))
            .collect()
    };
    // A user may qualify through several paths. Lock and deliver once in
    // canonical UUID order, including for chat, learning and forum events.
    selected.sort_unstable();
    selected.dedup();
    local_context!(db,"filter_stage" => "insert", "filter_selected" => selected.join(",")).await?;
    Ok(selected)
}
pub(super) async fn finish(db: &mut PgConnection) -> Result<()> {
    local_context!(db, "filter_stage" => "", "filter_targets" => "", "filter_selected" => "",
       "filter_kind" => "", "filter_origin" => "", "filter_resource" => "",
       "notice_start" => "", "notice_end" => "",
    )
    .await?;
    Ok(())
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
fn flag(row: &PgRow, name: &str) -> Result<bool> {
    Ok(row.try_get::<Option<bool>, _>(name)? == Some(true))
}
fn announcement_recipients(
    subscribers: Vec<dao::Subscriber>,
    company_only: bool,
    selection: super::audience::Audience,
    confirmed: &BTreeSet<String>,
) -> Vec<String> {
    subscribers
        .into_iter()
        .filter_map(|(id, enabled, blocked, member, invited)| {
            (enabled == Some(true)
                && !blocked
                && (!company_only || member)
                && (selection.allows(invited) || confirmed.contains(&id)))
            .then_some(id)
        })
        .collect()
}

async fn matching(db: &mut PgConnection, key: &str, course: bool) -> Result<Vec<String>> {
    let job = dao::job(db, key).await?;
    if text(&job, "status")? != Some("published") {
        return Ok(vec![]);
    }
    let run = text(&job, "course_run_id")?.is_some();
    if course && !run {
        return Ok(vec![]);
    }
    let now = jiff::Timestamp::now();
    let selection = super::audience::Audience::at(
        text(&job, "audience_state")?,
        text(&job, "audience")?,
        text(&job, "selection_ends_at")?,
        now,
    )?;
    let company = run && (flag(&job, "company_internal")? || flag(&job, "own_lecturers_only")?);
    let confirmed = dao::confirmed(db).await?;
    if i64::from(job.try_get::<i32, _>("capacity")?) <= confirmed.len() as i64 {
        return Ok(vec![]);
    }
    let confirmed: BTreeSet<_> = confirmed.into_iter().collect();
    if course {
        // offer_mail::complete already checked the complete future plan.
        // Do not load it again for the broad announcement.
        return Ok(announcement_recipients(
            dao::subscribers(db).await?,
            company,
            selection,
            &confirmed,
        ));
    }
    let slots = dao::slots(db).await?;
    let crate::invoice_repository::scheduled::OrderedSlots { rows: slots, times } =
        crate::invoice_repository::scheduled::OrderedSlots::new(slots)?;
    let Some(dates) = Dates::new(&times) else {
        return Ok(vec![]);
    };
    let end = Timestamp::from_microsecond(dates.last).map_err(|_| ReadError::Invalid)?;
    let open = |instant: Timestamp| -> Result<bool> {
        Ok(dates.first > instant.as_microsecond()
            && super::vacancies::before_deadline(text(&job, "claim_deadline")?, instant)?)
    };
    if !open(now)? {
        return Ok(vec![]);
    }
    let offer = Offer::from_times(&job, &slots, &times)?;
    let mut candidates = Vec::new();
    for row in dao::people(db).await? {
        let user: &str = row.try_get("id")?;
        let accepted = confirmed.contains(user);
        if !flag(&row, "job_updates")?
            || flag(&row, "blocked")?
            || (company && !flag(&row, "member")? && !flag(&row, "direct")?)
            || !selection.allows(flag(&row, "invited")?)
            || accepted
            || text(&job, "created_by")? == Some(user)
        {
            continue;
        }
        let requirements = Prerequisites::person(&row)?;
        if requirements == Prerequisites::MissingCv || offer.for_teacher(&row)?.is_none() {
            continue;
        }
        candidates.push((user.to_owned(), row, requirements))
    }
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    // Only the order of anonymous lesson and person edges crosses this
    // boundary. Stream the guarded calendar once for all candidate pages.
    {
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
    let required_topics = dao::subjects(db).await?;
    let mut topics = BTreeMap::new();
    let mut active = BTreeSet::new();
    if !required_topics.is_empty() {
        for (id, parent, archived) in dao::taxonomy(db).await? {
            if !archived {
                active.insert(id.clone());
            }
            topics.insert(id, parent);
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
                (*requirements == Prerequisites::CheckContract).then_some(id.as_str())
            })
            .collect::<Vec<_>>();
        let mut contracts = BTreeMap::<String, Vec<PgRow>>::new();
        if !needs_contract.is_empty() {
            for c in dao::contracts(db, &needs_contract).await? {
                contracts.entry(c.try_get("user_id")?).or_default().push(c);
            }
        }
        let mut eligible = Vec::new();
        let mut needs_credentials = Vec::new();
        for (id, person, requirements) in chunk {
            let id = id.as_str();
            if *requirements == Prerequisites::CheckContract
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
            for row in dao::credentials(db, &needs_credentials).await? {
                credentials
                    .entry(row.try_get("user_id")?)
                    .or_default()
                    .insert(row.try_get("topic_id")?, row);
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
    if !open(Timestamp::now())? {
        selected.clear();
    }
    Ok(selected)
}
// A null person denotes a lesson. Sort closures before openings at equal
// times, so appointments immediately before or after class remain valid.

async fn busy(db: &mut PgConnection, users: &[&str], dates: &Dates) -> Result<BTreeSet<String>> {
    // Bind only the envelope already computed from this job, local to the
    // transaction. The writer checks both endpoints against its scoped slots.
    let at = |us| {
        Timestamp::from_microsecond(us)
            .map(|t| t.to_string())
            .map_err(|_| ReadError::Invalid)
    };
    local_context!(&mut *db,"notice_start" => at(dates.first)?, "notice_end" => at(dates.last)?)
        .await?;
    let mut result = BTreeSet::new();
    let mut pending = BTreeMap::<String, u64>::new();
    let mut active_slots = 0_u64;
    let mut saw_slot = false;
    dao::visit_edges(db, users, |person, opening| {
        let Some(id) = person else {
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
            return Ok(());
        };
        if result.contains(id) {
            return Ok(());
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
        Ok(())
    })
    .await?;
    if !saw_slot || active_slots != 0 || !pending.is_empty() {
        return Err(ReadError::Invalid);
    }
    Ok(result)
}

#[cfg(test)]
mod announcement_tests {
    use super::*;
    use crate::invoice_repository::audience::Audience;
    #[test]
    fn announcement_respects_consent_blocks_and_private_audiences() {
        let subscribers = || {
            vec![
                ("regular".into(), Some(true), false, false, false),
                ("senior".into(), Some(true), false, true, true),
                ("declined".into(), Some(false), false, true, true),
                ("unknown".into(), None, false, true, true),
                ("blocked".into(), Some(true), true, true, true),
            ]
        };
        let confirmed = BTreeSet::new();
        let select = |company, audience| {
            announcement_recipients(subscribers(), company, audience, &confirmed)
        };
        assert_eq!(select(false, Audience::Open), ["regular", "senior"]);
        assert_eq!(select(true, Audience::Open), ["senior"]);
        assert_eq!(
            select(false, Audience::Invited { expires: None }),
            ["senior"]
        );
        assert!(select(false, Audience::Closed).is_empty());
    }
}
