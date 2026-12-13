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
const LIMIT: i64 = super::super::MAX_PAYMENTS as i64 + 1;
pub(super) async fn navigation(db: &mut PgConnection, p: Job) -> Result<Value> {
    let job = id(&p.p_job_id)?;
    let run: Option<String> = sqlx::query_scalar(
        "select run::text from private.discovery_navigation where id=$1::text::uuid",
    )
    .bind(&job)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let rooms=bounded(sqlx::query_as::<_,(String,String)>("select r.id::text,r.kind from private.discovery_rooms r
 join private.dispatch_scope a on a.id=$1::text::uuid and a.visible cross join private.reader_installation i
 where (r.kind='lecturer_course' and r.job_id=a.id) or (i.enabled and r.kind='participant_course' and r.course_run_id=a.course_run_id)
 order by r.kind,r.id limit $2").bind(job).bind(LIMIT).fetch_all(db).await?)?;
    Ok(
        json!({"course_id":run,"rooms":rooms.into_iter().map(|(id,kind)|json!({"id":id,"kind":kind})).collect::<Vec<_>>()}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_purpose: String,
    #[serde(default)]
    p_search: String,
    p_cursor: Option<Cursor>,
    #[serde(default = "size")]
    p_limit: usize,
    p_selected_id: Option<String>,
}
fn size() -> usize {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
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
        if !sqlx::query_scalar::<_, bool>(
            "select exists(select from private.reader_grants where permission='courses.manage')",
        )
        .fetch_one(&mut *db)
        .await?
        {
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
    let query = if courses {
        "select id::text,title,customer_name,course_run_id::text,time_zone,created_at::text from private.discovery_courses a order by a.created_at desc,a.course_run_id desc,a.job_created,a.id limit $1"
    } else {
        "select id::text,title,customer_name,course_run_id::text,time_zone,created_at::text from private.discovery_picker a order by a.created_at desc,a.id desc limit $1"
    };
    let mut seen = HashSet::new();
    let mut page = Vec::new();
    let mut selected = None;
    for r in bounded(sqlx::query(query).bind(LIMIT).fetch_all(&mut *db).await?)? {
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
        let times = if courses {
            "select course_run_id::text,starts_at::text from private.discovery_course_times where course_run_id=any($1::text[]::uuid[]) limit $2"
        } else {
            "select job_id::text,starts_at::text from private.discovery_times where job_id=any($1::text[]::uuid[]) limit $2"
        };
        for (k, v) in bounded(
            sqlx::query_as::<_, (String, String)>(times)
                .bind(keys)
                .bind(LIMIT)
                .fetch_all(db)
                .await?,
        )? {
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
