//! Shared rules for the private publication process. No session or
//! connection is created here, and no caller-provided identity is accepted.
use super::{ReadError, materials::validate, pricing::quote::Offer, subject};
use jiff::Timestamp;
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

/// The operator grants this login the scheduled offer projection only.
pub async fn material_evidence(db: &mut sqlx::PgConnection) -> sqlx::Result<Option<bool>> {
    use super::publication_material::{Source, evidence};
    evidence(db, Source::Scheduled).await
}

pub fn curriculum(text: &str) -> Result<(), ReadError> {
    validate::curriculum(&serde_json::from_str(text).map_err(|_| ReadError::Invalid)?)
}

/// Keep each delivery override paired with its session, including tied starts.
/// Database reads must reject overfull pages before accepting a partial plan.
pub struct OrderedSlots {
    pub(super) rows: Vec<PgRow>,
    pub(super) times: Vec<(Timestamp, Timestamp)>,
}
impl OrderedSlots {
    pub fn new(rows: Vec<PgRow>) -> Result<Self, ReadError> {
        let mut keyed = Vec::with_capacity(rows.len());
        for row in super::period::bounded(rows)? {
            let start = super::period::stamp(row.try_get("starts_at")?)?;
            let end = super::period::stamp(row.try_get("ends_at")?)?;
            if end <= start {
                return Err(ReadError::Invalid);
            }
            let id = super::parse_uuid_bytes(row.try_get("id")?).map_err(|_| ReadError::Invalid)?;
            keyed.push((start, id, end, row));
        }
        keyed.sort_unstable_by_key(|(start, id, _, _)| (*start, *id));
        let (rows, times) = keyed
            .into_iter()
            .map(|(start, _, end, row)| (row, (start, end)))
            .unzip();
        Ok(Self { rows, times })
    }

    pub fn period(&self) -> Option<(Timestamp, Timestamp)> {
        Some((self.times.first()?.0, self.times.iter().map(|t| t.1).max()?))
    }
}

pub struct Audience<'a> {
    offer: Offer<'a>,
    topics: subject::Areas,
    active: BTreeSet<String>,
    areas: BTreeSet<u8>,
    start: Timestamp,
    end: Timestamp,
}
impl<'a> Audience<'a> {
    pub fn new(
        job: &'a PgRow,
        slots: &OrderedSlots,
        topics: Vec<(String, Option<String>, bool, bool)>,
    ) -> Result<Self, ReadError> {
        let (start, end) = slots.period().ok_or(ReadError::Invalid)?;
        let mut tree = BTreeMap::new();
        let mut active = BTreeSet::new();
        let mut required = Vec::new();
        for (id, parent, available, selected) in topics {
            if available {
                active.insert(id.clone());
            }
            if selected {
                required.push(id.clone());
            }
            tree.insert(id, parent);
        }
        let topics = subject::Areas::new(&tree);
        let areas = required.iter().map(|id| topics.get(id)).collect();
        Ok(Self {
            offer: Offer::from_times(job, &slots.rows, &slots.times)?,
            topics,
            active,
            areas,
            start,
            end,
        })
    }
    /// Publication uses the same uninterrupted contract chain as the manual
    /// preview. An explicit invitation never depends on ranking hints.
    pub fn can_take(&self, person: &PgRow, contracts: &[PgRow]) -> Result<bool, ReadError> {
        use super::contracts::{Prerequisites, coverage};
        match Prerequisites::person(person)? {
            Prerequisites::MissingCv => return Ok(false),
            Prerequisites::CheckContract
                if coverage(
                    contracts,
                    self.start.as_microsecond(),
                    self.end.as_microsecond(),
                )?
                .is_none() =>
            {
                return Ok(false);
            }
            _ => {}
        }
        Ok(self.offer.for_teacher(person)?.is_some())
    }
    pub fn recommended(&self, person: &PgRow, credentials: Vec<PgRow>) -> Result<bool, ReadError> {
        let mut facts = BTreeMap::new();
        let mut areas = BTreeSet::new();
        for row in credentials {
            let topic: String = row.try_get("topic_id")?;
            if self.active.contains(&topic) {
                areas.insert(self.topics.get(&topic));
            }
            facts.insert(topic, row);
        }
        let profile = subject::Profile::candidate("scheduled", facts, areas, &self.areas);
        profile.matches("scheduled", person, self.end)
    }
}
