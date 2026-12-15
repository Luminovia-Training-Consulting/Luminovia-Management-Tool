//! A recommendation is a ranking hint, never a prerequisite for accepting a job.
use super::{ReadError, period::stamp};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, ReadError>;
type Topics = BTreeMap<String, Option<String>>;
pub(super) fn area(topics: &Topics, id: &str) -> u8 {
    let mut value = 3;
    let mut seen = BTreeSet::new();
    let mut next = Some(id);
    while let Some(key) = next {
        if !seen.insert(key) {
            break;
        }
        value = value.min(match key {
            "fbb0c720-bcdf-4c96-aac4-16931325ba01" => 1,
            "fbb0c720-bcdf-4c96-aac4-16931325ba02" => 2,
            _ => 3,
        });
        next = topics.get(key).and_then(Option::as_deref);
    }
    value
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
        let selected=sqlx::query_as::<_,(String,String)>("select id::text,topic_id::text from private.notice_offer_requirements where id=any($1::text[]::uuid[])").bind(keys).fetch_all(&mut *db).await?;
        Self::from_topics(db, selected).await
    }
    pub(super) async fn from_topics(
        db: &mut PgConnection,
        selected: Vec<(String, String)>,
    ) -> Result<Self> {
        let mut credentials = BTreeMap::<String, PgRow>::new();
        for r in sqlx::query("select topic_id::text,verified,valid_until::text,evidence from private.notice_credentials").fetch_all(&mut *db).await?{
 credentials.insert(r.try_get("topic_id")?,r);
 }
        let mut areas = BTreeSet::new();
        let mut offers = BTreeMap::<String, BTreeSet<u8>>::new();
        if !selected.is_empty() {
            let mut topics = Topics::new();
            let mut active = vec![];
            for (id,parent,archived) in sqlx::query_as::<_,(String,Option<String>,bool)>("select id::text,parent_id::text,archived_at is not null from private.notice_taxonomy").fetch_all(db).await?{
 if !archived&&credentials.contains_key(&id){active.push(id.clone())}
 topics.insert(id,parent);
 }
            for k in active {
                areas.insert(area(&topics, &k));
            }
            for (job, k) in selected {
                offers.entry(job).or_default().insert(area(&topics, &k));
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
