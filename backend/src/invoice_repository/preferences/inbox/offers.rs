//! An offer notice must still represent the complete published course.
//! Load profile and taxonomy once, outside the per-offer loop.
use super::*;
use sqlx::postgres::PgRow;
type Slots = BTreeSet<(String, Timestamp, Timestamp)>;
type Topics = BTreeMap<String, Option<String>>;
fn area(topics: &Topics, id: &str) -> u8 {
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
struct Profile {
    credentials: BTreeMap<String, PgRow>,
    offers: BTreeMap<String, BTreeSet<u8>>,
    areas: BTreeSet<u8>,
}
impl Profile {
    async fn load(db: &mut PgConnection, keys: &[&str]) -> Result<Self> {
        let mut credentials = BTreeMap::<String, PgRow>::new();
        for r in sqlx::query("select topic_id::text,verified,valid_until::text,evidence from private.notice_credentials").fetch_all(&mut *db).await?{
 credentials.insert(r.try_get("topic_id")?,r);
 }
        let selected=sqlx::query_as::<_,(String,String)>("select id::text,topic_id::text from private.notice_offer_requirements where id=any($1::text[]::uuid[])")
 .bind(keys).fetch_all(&mut *db).await?;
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
    fn matches(&self, id: &str, r: &PgRow, end: Timestamp) -> Result<bool> {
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
                || (r.try_get::<bool, _>("evidence")? && !c.try_get::<bool, _>("evidence")?)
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
pub(super) async fn resolve(
    db: &mut PgConnection,
    s: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let ids = selected(rows, &["course_offer_published"]);
    if ids.is_empty() {
        return Ok(());
    }
    let mut offers = BTreeMap::<String, PgRow>::new();
    for row in sqlx::query("select id::text,title,status,claim_deadline::text,urgent_reopened_at is not null as urgent,
 teaching_language,languages,required,qualifications,evidence,exempt from private.notice_offers where id=any($1::text[]::uuid[])")
 .bind(ids).fetch_all(&mut *db).await?{
 if row.try_get::<&str,_>("status")?!="published"||row.try_get::<bool,_>("urgent")?{continue}
 if let Some(deadline)=row.try_get::<Option<&str>,_>("claim_deadline")?&&deadline!="infinity"&&(deadline=="-infinity"||stamp(deadline)?<=s.at){continue}
 offers.insert(row.try_get("id")?,row);
 }
    if offers.is_empty() {
        return Ok(());
    }
    let keys = offers.keys().map(String::as_str).collect::<Vec<_>>();
    let mut slots = BTreeMap::<String, (Slots, Slots)>::new();
    let mut incomplete = BTreeSet::<String>::new();
    for r in sqlx::query("select id::text,slot::text,starts_at::text,ends_at::text,false as plan from private.notice_offer_slots where id=any($1::text[]::uuid[])
 union all select id::text,slot::text,starts_at::text,ends_at::text,true from private.notice_offer_plan where id=any($1::text[]::uuid[])")
 .bind(&keys).fetch_all(&mut *db).await?{
 let job:String=r.try_get("id")?;
 let Some(slot)=r.try_get("slot")? else{incomplete.insert(job);continue};
 let start=stamp(r.try_get("starts_at")?)?;
 let end=stamp(r.try_get("ends_at")?)?;
 if start<=s.at||end<=start{incomplete.insert(job);continue}
 let pair=slots.entry(job.clone()).or_default();
 let group=if r.try_get("plan")?{&mut pair.1}else{&mut pair.0};
 if !group.insert((slot,start,end)){incomplete.insert(job);}
 }
    let profile = Profile::load(db, &keys).await?;
    for n in rows.iter().filter(|n| n.kind == "course_offer_published") {
        let Some(k) = &n.resource else { continue };
        let (Some((actual, plan)), Some(offer)) = (slots.get(k), offers.get(k)) else {
            continue;
        };
        if incomplete.contains(k) || actual != plan {
            continue;
        }
        if let Some(last) = plan.iter().map(|(_, _, end)| *end).max()
            && profile.matches(k, offer, last)?
        {
            out.put(n, format!("/jobs/{k}"), offer.try_get("title")?);
        }
    }
    Ok(())
}
