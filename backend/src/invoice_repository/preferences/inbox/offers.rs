//! An offer notice must still represent the complete published course.
//! Load profile and taxonomy once, outside the per-offer loop.
use super::*;
use sqlx::postgres::PgRow;
type Slots = BTreeSet<(String, Timestamp, Timestamp)>;
use crate::invoice_repository::subject::Profile;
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
    let profile = Profile::for_notices(db, &keys).await?;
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
