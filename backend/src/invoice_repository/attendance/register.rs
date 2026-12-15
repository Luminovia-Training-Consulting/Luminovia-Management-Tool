use super::*;
use std::collections::HashMap;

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

fn mark(row: &PgRow, retained: bool) -> Result<Value> {
    let state = row.try_get::<Option<&str>, _>("state")?;
    let status = row
        .try_get::<Option<&str>, _>("register_status")?
        .or(match state {
            Some("attended") => Some("present"),
            Some("absent") => Some("absent"),
            _ if retained => Some("reported"),
            _ => None,
        });
    let time = |key: &str| -> Result<Option<String>> {
        row.try_get::<Option<&str>, _>(key)?
            .map(super::super::records::instant)
            .transpose()
    };
    let mut item = json!({"status":status,"user_id":text(row,"user_id")?,"name":text(row,"name")?,
    "arrival_at":time("arrival_at")?,"departure_at":time("departure_at")?});
    let note = row.try_get::<Option<&str>, _>("note")?;
    if retained {
        item["note"] = json!(note);
        item["session_id"] = json!(text(row, "session_id")?);
        item["starts_at"] = json!(time("starts_at")?);
        item["ends_at"] = json!(time("ends_at")?);
    } else {
        item["version"] = json!(
            row.try_get::<Option<i32>, _>("version")?
                .unwrap_or_default()
        );
        item["note"] = json!(note.unwrap_or_default());
    }
    Ok(item)
}

pub(super) async fn read(db: &mut PgConnection, input: Session) -> Result<Value> {
    use super::super::records::instant;
    context(db, &id(&input.p_run_id)?, &id(&input.p_session_id)?).await?;
    let slot = sqlx::query(
        "select id::text,starts_at::text,ends_at::text,time_zone from private.att_session",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let members=sqlx::query("select m.user_id::text,m.name,a.state,a.register_status,a.arrival_at::text,a.departure_at::text,
    a.staff_note note,a.version from private.att_members m left join private.att_marks a on a.user_id=m.user_id and a.run_id=m.run_id
    order by m.name,m.user_id").fetch_all(&mut *db).await?;
    let items = members
        .iter()
        .map(|m| mark(m, false))
        .collect::<Result<Vec<_>>>()?;
    let mut history = Vec::new();
    for r in sqlx::query("select id::text,user_id::text,actor_id::text,old_state::text,new_state::text,reason,created_at::text
    from private.att_audit x order by x.created_at desc,x.id desc").fetch_all(&mut *db).await?{
        let state=|key:&str|->Result<Option<Value>>{r.try_get::<Option<&str>,_>(key)?.map(parse).transpose()};
        history.push(json!({"id":text(&r,"id")?,"user_id":r.try_get::<Option<&str>,_>("user_id")?,
        "actor_id":r.try_get::<Option<&str>,_>("actor_id")?,"old_state":state("old_state")?,
        "new_state":state("new_state")?,"reason":r.try_get::<Option<&str>,_>("reason")?,"created_at":instant(text(&r,"created_at")?)?}));
    }
    let mut evidence = Vec::new();
    for r in sqlx::query("select id::text,resource_id::text,version_id::text,name,attached_at::text from private.att_evidence x
    order by x.attached_at,x.id").fetch_all(db).await?{
        evidence.push(json!({"id":text(&r,"id")?,"resource_id":r.try_get::<Option<&str>,_>("resource_id")?,
        "version_id":text(&r,"version_id")?,"name":text(&r,"name")?,"attached_at":instant(text(&r,"attached_at")?)?}));
    }
    Ok(
        json!({"session_id":text(&slot,"id")?,"time_zone":text(&slot,"time_zone")?,
    "starts_at":instant(text(&slot,"starts_at")?)?,"ends_at":instant(text(&slot,"ends_at")?)?,
    "rows":items,"history":history,"evidence":evidence}),
    )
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
    // One snapshot for the class size, roster and visible marks. The extra
    // person is only a cursor sentinel. Never download their attendance.
    let observed = Timestamp::now();
    let mut rows = sqlx::query(
        "with roster as materialized (
           select distinct user_id::text uid,name from private.att_members
           where $1::text is null or user_id>$1::text::uuid order by uid limit 51
         )
         select 'person' kind,uid,name,null::text state,null::text register_status,
                null::bigint minutes,null::text starts_at,null::text ends_at,
                null::text arrival_at,null::text departure_at from roster
         union all select 'run',null,null,null,null,null,null,null,null,null from private.att_runs
         union all select 'mark',m.user_id::text,null,m.state::text,m.register_status::text,
                m.minutes::bigint,m.starts_at::text,m.ends_at::text,m.arrival_at::text,m.departure_at::text
         from private.att_marks m join (select uid from roster order by uid limit 50) p
           on m.user_id=p.uid::uuid",
    )
    .bind(after)
    .fetch(db);
    let mut count = 0_usize;
    let mut page = Vec::with_capacity(51);
    let mut totals = HashMap::<String, Counts>::with_capacity(50);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match text(&row, "kind")? {
            "run" => count += 1,
            "person" => page.push((
                text(&row, "uid")?.to_owned(),
                text(&row, "name")?.to_owned(),
            )),
            "mark" => totals
                .entry(text(&row, "uid")?.to_owned())
                .or_default()
                .add(&row, observed)?,
            _ => return Err(INVALID),
        }
    }
    page.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let more = page.len() > 50;
    page.truncate(50);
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
    let rows=sqlx::query("select session_id::text,starts_at::text,ends_at::text,user_id::text,name,state,register_status,arrival_at::text,departure_at::text,note
 from private.att_retained_marks m where $1::text is null or (m.starts_at,m.session_id,m.user_id)>($1::text::timestamptz,$2::text::uuid,$3::text::uuid)
 order by m.starts_at,m.session_id,m.user_id limit 51")
 .bind(cursor.at).bind(cursor.key).bind(user).fetch_all(&mut *db).await?;
    let more = rows.len() > 50;
    let items = rows
        .iter()
        .take(50)
        .map(|row| mark(row, true))
        .collect::<Result<Vec<_>>>()?;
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
