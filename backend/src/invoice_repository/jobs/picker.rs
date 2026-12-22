use super::{
    super::{
        canonical::canonical,
        period::{bounded, stamp, utc},
        training::receipts::fingerprint,
    },
    *,
};
use jiff::Timestamp;
use std::collections::{HashMap, HashSet};
mod dao;
const LIMIT: u64 = super::super::MAX_PAYMENTS as u64 + 1;
pub(super) async fn navigation(db: &mut PgConnection, p: Job) -> Result<Value> {
    let job = id(&p.p_job_id)?;
    let run = dao::course_run(db, &job).await?.ok_or(DENIED)?;
    let rooms = bounded(dao::rooms(db, &job, LIMIT).await?)?;
    Ok(
        json!({"course_id":run,"rooms":rooms.into_iter().map(|(id,kind)|json!({"id":id,"kind":kind})).collect::<Vec<_>>()}),
    )
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobPickerInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    p_purpose: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    p_cursor: Option<Cursor>,
    #[serde(default = "size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
    p_selected_id: Option<String>,
}
fn size() -> usize {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobPickerCursor"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Cursor {
    at: String,
    id: String,
    fingerprint: String,
}
struct Choice {
    key: String,
    created: Timestamp,
    item: Value,
}
pub(super) async fn list(db: &mut PgConnection, p: Request) -> Result<Value> {
    let courses = match p.p_purpose.as_str() {
        "job_attachment" => false,
        "participant_course" => true,
        _ => return Err(BAD),
    };
    if !(1..=100).contains(&p.p_limit)
        || p.p_search.chars().count() > 160
        || p.p_search.contains('\0')
    {
        return Err(BAD);
    }
    if courses {
        if !dao::can_manage_courses(db).await? {
            return Err(DENIED);
        }
    } else {
        authorize(db, Scope::Manager, false).await?
    }
    let search = p.p_search.to_lowercase();
    let hash = fingerprint(&canonical(&json!([p.p_purpose, search])));
    let before = if let Some(cursor) = p.p_cursor {
        if cursor.fingerprint != hash {
            return Err(BAD);
        }
        Some((
            cursor.at.parse::<Timestamp>().map_err(|_| BAD)?,
            id(&cursor.id)?,
        ))
    } else {
        None
    };
    let wanted = p.p_selected_id.as_deref().map(id).transpose()?;
    // For course picks return the oldest job as the stable representative. A
    // previously selected job retains its actual ID even when off-page.
    let mut seen = HashSet::new();
    let mut page = Vec::new();
    let mut selected = None;
    for r in bounded(dao::choices(db, courses, LIMIT).await?)? {
        let job: &str = r.try_get(0)?;
        let run: Option<&str> = r.try_get(3)?;
        let key = if courses { run.ok_or(INVALID)? } else { job };
        let created = stamp(r.try_get(5)?)?;
        let title: &str = r.try_get(1)?;
        let customer = r.try_get::<Option<&str>, _>(2)?.unwrap_or_default();
        let chosen = wanted.as_deref() == Some(job);
        let include = page.len() <= p.p_limit
            && (!courses || seen.insert(key.to_owned()))
            && before
                .as_ref()
                .is_none_or(|(time, k)| (created, key) < (*time, k.as_str()))
            && (search.is_empty()
                || format!("{title} {customer}")
                    .to_lowercase()
                    .contains(&search));
        if !chosen && !include {
            continue;
        }
        let item = json!({"id":job,"title":title,"customer_name":customer,"course_run_id":run,"time_zone":r.try_get::<&str,_>(4)?});
        if chosen {
            selected = Some(Choice {
                key: key.to_owned(),
                created,
                item: item.clone(),
            })
        }
        if include {
            page.push(Choice {
                key: key.to_owned(),
                created,
                item,
            })
        }
        if page.len() > p.p_limit && (wanted.is_none() || selected.is_some()) {
            break;
        }
    }
    let more = page.len() > p.p_limit;
    page.truncate(p.p_limit);
    let keys = page
        .iter()
        .chain(&selected)
        .map(|p| p.key.as_str())
        .collect::<Vec<_>>();
    let mut starts = HashMap::<String, Timestamp>::new();
    if !keys.is_empty() {
        for (k, v) in bounded(dao::times(db, courses, &keys, LIMIT).await?)? {
            let at = stamp(&v)?;
            starts
                .entry(k)
                .and_modify(|t| *t = (*t).min(at))
                .or_insert(at);
        }
    }
    for entry in page.iter_mut().chain(&mut selected) {
        entry.item["starts_at"] = json!(starts.get(&entry.key).copied().map(utc))
    }
    let next = page
        .last()
        .filter(|_| more)
        .map(|e| json!({"id":e.key,"at":utc(e.created),"fingerprint":hash}));
    Ok(
        json!({"items":page.into_iter().map(|e|e.item).collect::<Vec<_>>(),"selected":selected.map(|e|e.item),"next_cursor":next,"has_more":more}),
    )
}
