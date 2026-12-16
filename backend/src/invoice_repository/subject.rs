//! A recommendation is a ranking hint, never a prerequisite for accepting a job.
use super::{ReadError, period::stamp};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, ReadError>;
type Topics = BTreeMap<String, Option<String>>;
/// Build the index once per visible taxonomy. Traverse descendants in
/// priority order so even a cycle containing both roots takes the lower code.
/// A missing root row still classifies topics that refer to its ID.
pub(super) struct Areas(std::collections::HashMap<String, u8>);
impl Areas {
    pub(super) fn new(topics: &Topics) -> Self {
        use std::collections::{HashMap, hash_map::Entry};
        let mut children = HashMap::<&str, Vec<&str>>::new();
        for (id, parent) in topics {
            if let Some(parent) = parent {
                children.entry(parent).or_default().push(id);
            }
        }
        let mut codes = HashMap::new();
        for (root, code) in [
            ("fbb0c720-bcdf-4c96-aac4-16931325ba01", 1),
            ("fbb0c720-bcdf-4c96-aac4-16931325ba02", 2),
        ] {
            let mut pending = vec![root];
            while let Some(id) = pending.pop() {
                if let Entry::Vacant(entry) = codes.entry(id.to_owned()) {
                    entry.insert(code);
                    if let Some(next) = children.remove(id) {
                        pending.extend(next);
                    }
                }
            }
        }
        Self(codes)
    }
    pub(super) fn get(&self, id: &str) -> u8 {
        self.0.get(id).copied().unwrap_or(3)
    }
}
pub(super) struct Profile {
    credentials: BTreeMap<String, PgRow>,
    offers: BTreeMap<String, BTreeSet<u8>>,
    areas: BTreeSet<u8>,
}
impl Profile {
    pub(super) fn candidate(
        key: &str,
        credentials: BTreeMap<String, PgRow>,
        areas: BTreeSet<u8>,
        required: &BTreeSet<u8>,
    ) -> Self {
        let mut offers = BTreeMap::new();
        if !required.is_empty() {
            offers.insert(key.to_owned(), required.clone());
        }
        Self {
            credentials,
            areas,
            offers,
        }
    }
    pub(super) async fn for_notices(db: &mut PgConnection, keys: &[&str]) -> Result<Self> {
        let selected =
            crate::invoice_repository::projection_dao::notice_offer_requirements_for_many_id(&keys)
                .record_all::<(String, String)>(&mut *db)
                .await?;
        Self::from_topics(db, selected).await
    }
    pub(super) async fn from_topics(
        db: &mut PgConnection,
        selected: Vec<(String, String)>,
    ) -> Result<Self> {
        let mut credentials = BTreeMap::<String, PgRow>::new();
        for r in crate::invoice_repository::projection_dao::notice_credentials()
            .row_all(&mut *db)
            .await?
        {
            credentials.insert(r.try_get("topic_id")?, r);
        }
        let mut areas = BTreeSet::new();
        let mut offers = BTreeMap::<String, BTreeSet<u8>>::new();
        if !selected.is_empty() {
            let mut topics = Topics::new();
            let mut active = vec![];
            for (id, parent, archived) in
                crate::invoice_repository::projection_dao::notice_taxonomy()
                    .record_all::<(String, Option<String>, bool)>(db)
                    .await?
            {
                if !archived && credentials.contains_key(&id) {
                    active.push(id.clone())
                }
                topics.insert(id, parent);
            }
            let index = Areas::new(&topics);
            for k in active {
                areas.insert(index.get(&k));
            }
            for (job, k) in selected {
                offers.entry(job).or_default().insert(index.get(&k));
            }
        }
        Ok(Self {
            credentials,
            areas,
            offers,
        })
    }
    pub(super) fn matches(&self, id: &str, r: &PgRow, end: Timestamp) -> Result<bool> {
        if r.try_get("exempt")? {
            return Ok(true);
        }
        if self
            .offers
            .get(id)
            .is_some_and(|required| self.areas.is_disjoint(required))
        {
            return Ok(false);
        }
        let values = |key: &str| -> Result<Vec<String>> {
            Ok(r.try_get::<Option<Vec<String>>, _>(key)?
                .unwrap_or_default())
        };
        let languages = values("languages")?;
        if r.try_get::<Option<String>, _>("teaching_language")?
            .is_some_and(|lang| !languages.contains(&lang))
            || values("required")?
                .iter()
                .any(|lang| !languages.contains(lang))
        {
            return Ok(false);
        }
        for topic in values("qualifications")? {
            let Some(c) = self.credentials.get(&topic) else {
                return Ok(false);
            };
            if !c.try_get::<bool, _>("verified")?
                || (r.try_get::<Option<bool>, _>("evidence")?.unwrap_or(false)
                    && !c.try_get::<bool, _>("evidence")?)
            {
                return Ok(false);
            }
            if let Some(until) = c.try_get::<Option<&str>, _>("valid_until")?
                && until != "infinity"
                && (until == "-infinity" || stamp(until)? < end)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
