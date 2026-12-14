use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    p_after_user_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Session {
    p_run_id: String,
    p_session_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspection {
    p_organisation_id: String,
    p_run_id: String,
    p_reason: String,
    p_after_start: Option<String>,
    p_after_session_id: Option<String>,
    p_after_user_id: Option<String>,
}

fn normalize(item: &mut Value, retained: bool) -> Result<()> {
    let fields = item.as_object_mut().ok_or(INVALID)?;
    let state = fields.remove("state").ok_or(INVALID)?;
    let mut status = fields.remove("register_status").ok_or(INVALID)?;
    if status.is_null() {
        status = match state.as_str() {
            Some("attended") => json!("present"),
            Some("absent") => json!("absent"),
            _ if retained => json!("reported"),
            _ => Value::Null,
        };
    }
    fields.insert("status".into(), status);
    Ok(())
}
fn rows(raw: Vec<String>) -> Result<Vec<Value>> {
    raw.iter().map(|s| parse(s)).collect()
}

pub(super) async fn read(db: &mut PgConnection, input: Session) -> Result<Value> {
    context(db, &id(&input.p_run_id)?, &id(&input.p_session_id)?).await?;
    let source: String = sqlx::query_scalar(
        "select row_to_json(t)::text from
 (select id session_id,starts_at,ends_at,time_zone from private.att_session) t",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut result = parse(&source)?;
    let mut members=rows(sqlx::query_scalar("select row_to_json(t)::text from (
 select m.user_id,m.name,a.state,a.register_status,a.arrival_at,a.departure_at,
 coalesce(a.staff_note,'') note,coalesce(a.version,0) version
 from private.att_members m left join private.att_marks a on a.user_id=m.user_id and a.run_id=m.run_id
 ) t order by t.name,t.user_id").fetch_all(&mut *db).await?)?;
    for member in &mut members {
        normalize(member, false)?;
    }
    let history=rows(sqlx::query_scalar("select row_to_json(x)::text from private.att_audit x order by x.created_at desc,x.id desc")
 .fetch_all(&mut *db).await?)?;
    let evidence = rows(
        sqlx::query_scalar(
            "select row_to_json(x)::text from private.att_evidence x order by x.attached_at,x.id",
        )
        .fetch_all(db)
        .await?,
    )?;
    result["rows"] = Value::Array(members);
    result["history"] = Value::Array(history);
    result["evidence"] = Value::Array(evidence);
    Ok(result)
}

#[derive(Default)]
struct Counts {
    present: i64,
    absent: i64,
    excused: i64,
    minutes: i64,
}
impl Counts {
    fn add(&mut self, mark: &PgRow, now: Timestamp) -> Result<()> {
        let status = mark.try_get::<Option<&str>, _>("register_status")?;
        let state = text(mark, "state")?;
        match status.unwrap_or(state) {
            "absent" => self.absent += 1,
            "excused" => self.excused += 1,
            "present" | "attended" => {
                self.present += 1;
                let end = stamp(text(mark, "ends_at")?)?;
                let mut minutes = mark.try_get::<i64, _>("minutes")?;
                if end > now {
                    let start = stamp(text(mark, "starts_at")?)?;
                    let arrival = mark
                        .try_get::<Option<&str>, _>("arrival_at")?
                        .map(stamp)
                        .transpose()?
                        .unwrap_or(start);
                    let departure = mark
                        .try_get::<Option<&str>, _>("departure_at")?
                        .map(stamp)
                        .transpose()?
                        .unwrap_or(end);
                    minutes = minutes.min(marks::minutes(start.max(arrival), departure.min(now)));
                }
                self.minutes = self.minutes.checked_add(minutes).ok_or(INVALID)?;
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) async fn summary(db: &mut PgConnection, input: Page) -> Result<Value> {
    context(db, &id(&input.p_run_id)?, "").await?;
    let after = input.p_after_user_id.as_deref().map(id).transpose()?;
    let (internal,premium,standard,class_name):(bool,bool,bool,Option<String>)=sqlx::query_as(
 "select s.edition='internal',s.premium,s.standard_only,c.class_name from private.att_scope s left join private.att_class c on c.id=s.id")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if (internal && !premium) || (!internal && standard) {
        return Err(DENIED);
    }
    let count: i64 = sqlx::query_scalar("select count(*) from private.att_runs")
        .fetch_one(&mut *db)
        .await?;
    let mut page: Vec<(String, String)> = sqlx::query_as(
        "select distinct user_id::text as uid,name from private.att_members
 where $1::text is null or user_id>$1::text::uuid order by uid limit 51",
    )
    .bind(after)
    .fetch_all(&mut *db)
    .await?;
    let more = page.len() > 50;
    page.truncate(50);
    let keys = page.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let mut totals = BTreeMap::<String, Counts>::new();
    let marks = sqlx::query(
        "select user_id::text,state,register_status,minutes::bigint,starts_at::text,ends_at::text,
 arrival_at::text,departure_at::text,statement_timestamp()::text as observed
 from private.att_marks where user_id=any($1::text[]::uuid[])",
    )
    .bind(keys)
    .fetch_all(db)
    .await?;
    for mark in marks {
        let item = totals.entry(text(&mark, "user_id")?.into()).or_default();
        item.add(&mark, stamp(text(&mark, "observed")?)?)?;
    }
    let next = page.last().filter(|_| more).map(|p| p.0.clone());
    let items=page.into_iter().map(|(key,name)|{
 let counts=totals.remove(&key).unwrap_or_default();
 json!({"user_id":key,"name":name,"present":counts.present,"absent":counts.absent,"excused":counts.excused,"minutes":counts.minutes})
 }).collect::<Vec<_>>();
    Ok(json!({"class_name":class_name,"course_count":count,"rows":items,"next_after":next}))
}

pub(super) async fn inspect(db: &mut PgConnection, input: Inspection) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let org = id(&input.p_organisation_id)?;
    context(db, &run, "").await?;
    profile(db).await?;
    sqlx::query("select user_id from private.att_lock_roles where role='admin' for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let zone:String=sqlx::query_scalar("select r.time_zone from private.att_inspect_run r join private.att_inspect_company c on c.id=r.organisation_id
 where c.id=$1::text::uuid for share of r,c").bind(&org).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let reason = bounded(&input.p_reason, 8, 300)?;
    let cursor = Cursor::new(input.p_after_start, input.p_after_session_id, 50, 50)?;
    let user = input.p_after_user_id.as_deref().map(id).transpose()?;
    if cursor.at.is_some() != user.is_some() {
        return Err(BAD);
    }
    let mut items=rows(sqlx::query_scalar("select row_to_json(m)::text from private.att_retained_marks m
 where $1::text is null or (m.starts_at,m.session_id,m.user_id)>($1::text::timestamptz,$2::text::uuid,$3::text::uuid)
 order by m.starts_at,m.session_id,m.user_id limit 51")
 .bind(cursor.at).bind(cursor.key).bind(user).fetch_all(&mut *db).await?)?;
    let more = items.len() > 50;
    items.truncate(50);
    for item in &mut items {
        normalize(item, true)?
    }
    let next=items.last().filter(|_|more).map(|item|json!({"starts_at":item["starts_at"],"session_id":item["session_id"],"user_id":item["user_id"]}));
    audit(
        db,
        "course.retained_attendance_inspected",
        &run,
        json!({"organisation_id":org,"purpose":reason,"returned_count":items.len()}),
    )
    .await?;
    Ok(json!({"time_zone":zone,"items":items,"next_cursor":next}))
}
