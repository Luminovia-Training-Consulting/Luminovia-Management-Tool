//! Calendar invitations are bound to an exact event version. Retries may
//! confirm the same revision but never resurrect a withdrawn invitation.
use super::{
    super::{
        parse_uuid_bytes,
        period::{bounded, stamp},
        records::instant,
    },
    *,
};
const DENIED: ReadError = ReadError::Denied;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_event_id: Option<String>,
    p_event_version: Option<i32>,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_event_id: String,
    p_event_version: i32,
    p_search: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Invite {
    p_event_id: String,
    p_event_version: i32,
    p_user_code: String,
    p_invited: bool,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    p_event_id: String,
    p_event_version: i32,
    p_response: String,
    p_expected_revision: i32,
}
fn valid(id: &str) -> Result<()> {
    parse_uuid_bytes(id).map(|_| ()).map_err(|_| BAD)
}
fn repeat(previous: i32, expected: i32) -> bool {
    previous == expected || Some(previous) == expected.checked_add(1)
}
async fn require_event(db: &mut PgConnection, id: &str, version: i32, manage: bool) -> Result<()> {
    valid(id)?;
    if manage {
        sqlx::query("select id from private.invite_actor where manager")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let end = sqlx::query_scalar::<_, String>(
        "select ends_at::text from private.invite_events where id=$1::text::uuid and version=$2",
    )
    .bind(id)
    .bind(version)
    .fetch_optional(db)
    .await?;
    if end
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_none_or(|t| t <= Timestamp::now())
    {
        return Err(if manage { STALE } else { DENIED });
    }
    Ok(())
}
pub(super) async fn list(db: &mut PgConnection, page: Page) -> Result<Value> {
    if page.p_after_at.is_some() != page.p_after_id.is_some()
        || page.p_after_at.is_some()
            && (page.p_event_id.is_some() || page.p_event_version.is_some())
    {
        return Err(BAD);
    }
    if let Some(version) = page.p_event_version {
        let id = page.p_event_id.ok_or(BAD)?;
        require_event(db, &id, version, true).await?;
        let rows=bounded(sqlx::query_as::<_,(String,String,i32,String,bool)>("select p.code,p.display_name,r.revision,r.response,r.withdrawn
            from private.invite_roster r join private.invite_people p on p.id=r.recipient_id
            where r.event_id=$1::text::uuid and r.event_version=$2 order by p.display_name,p.code limit 50001")
            .bind(id).bind(version).fetch_all(db).await?)?;
        return Ok(Value::Array(rows.into_iter().map(|(code,name,revision,response,withdrawn)|json!({
            "user_code":code,"name":name,"revision":revision,"response":response,"withdrawn":withdrawn})).collect()));
    }
    for id in [&page.p_event_id, &page.p_after_id].into_iter().flatten() {
        valid(id)?;
    }
    let after = page
        .p_after_at
        .map(|s| s.parse::<Timestamp>().map(utc).map_err(|_| BAD))
        .transpose()?;
    let rows=sqlx::query("select e.id::text,e.version,e.title,e.starts_at::text,e.ends_at::text,e.time_zone,r.revision,r.response
        from private.invite_roster r join private.invite_events e on e.id=r.event_id and e.version=r.event_version
        where r.recipient_id=auth.uid() and not r.withdrawn and e.ends_at>$1::text::timestamptz and ($2::text is null or e.id=$2::text::uuid)
        and ($3::text is null or (e.starts_at,e.id)>($3::text::timestamptz,$4::text::uuid)) order by e.starts_at,e.id limit 51")
        .bind(utc(Timestamp::now())).bind(page.p_event_id).bind(after).bind(page.p_after_id).fetch_all(db).await?;
    let more = rows.len() > 50;
    let mut list = Vec::new();
    for row in rows.into_iter().take(50) {
        let s = |name: &str| row.try_get::<&str, _>(name);
        list.push(json!({"event_id":s("id")?,"event_version":row.try_get::<i32,_>("version")?,"title":s("title")?,
            "starts_at":instant(s("starts_at")?)?,"ends_at":instant(s("ends_at")?)?,"time_zone":s("time_zone")?,
            "revision":row.try_get::<i32,_>("revision")?,"response":s("response")?}));
    }
    let next = list
        .last()
        .filter(|_| more)
        .map(|v| json!({"at":v["starts_at"],"id":v["event_id"]}));
    Ok(json!({"items":list,"next_cursor":next}))
}
pub(super) async fn recipients(db: &mut PgConnection, q: Search) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    require_event(db, &id, version, true).await?;
    if q.p_search.chars().count() > 120 {
        return Err(BAD);
    }
    let search = q.p_search.trim_matches(' ').to_lowercase();
    if search.chars().count() < 2 {
        return Ok(json!([]));
    }
    let mut values = Vec::new();
    let mut cursor: Option<(String, String)> = None;
    loop {
        let rows=sqlx::query_as::<_,(String,String,Option<i32>)>("select p.code,p.display_name,r.revision
            from private.invite_people p left join private.invite_roster r on r.recipient_id=p.id and r.event_id=$1::text::uuid and r.event_version=$2
            where p.active and p.eligible and r.withdrawn is distinct from false and ($3::text is null or (p.display_name,p.code)>($3,$4))
            order by p.display_name,p.code limit 256").bind(&id).bind(version)
            .bind(cursor.as_ref().map(|c|&c.0)).bind(cursor.as_ref().map(|c|&c.1)).fetch_all(&mut *db).await?;
        for (code, name, revision) in &rows {
            if name.to_lowercase().contains(&search) {
                values.push(
                    json!({"user_code":code,"name":name,"revision":revision.unwrap_or_default()}),
                );
                if values.len() == 25 {
                    return Ok(Value::Array(values));
                }
            }
        }
        if rows.len() < 256 {
            break;
        }
        cursor = rows
            .into_iter()
            .next_back()
            .map(|(code, name, _)| (name, code));
    }
    Ok(Value::Array(values))
}
fn valid_code(code: &str) -> bool {
    let mut groups = code.split('-');
    groups.next() == Some("LV")
        && (0..5).all(|_| {
            groups
                .next()
                .is_some_and(|part| part.len() == 4 && part.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        && groups.next().is_none()
}
async fn notify(db: &mut PgConnection, event: &str, recipient: &str) -> Result<()> {
    let result = sqlx::query(
        "update private.invite_notice set read_at=null,created_at=$3::text::timestamptz
        where user_id=$1::text::uuid and resource_id=$2::text::uuid",
    )
    .bind(recipient)
    .bind(event)
    .bind(utc(Timestamp::now()))
    .execute(&mut *db)
    .await?;
    if result.rows_affected() == 0 {
        sqlx::query("insert into private.invite_notice(user_id,kind,resource_id) values($1::text::uuid,'calendar_invitation',$2::text::uuid)")
            .bind(recipient).bind(event).execute(db).await?;
    }
    Ok(())
}
pub(super) async fn invite(db: &mut PgConnection, q: Invite) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    let expected = q.p_expected_revision;
    let invite = q.p_invited;
    let code = q.p_user_code.trim_matches(' ').to_ascii_uppercase();
    if !valid_code(&code) || expected < 0 {
        return Err(BAD);
    }
    require_event(db, &id, version, true).await?;
    let (recipient, active, eligible) = sqlx::query_as::<_, (String, bool, bool)>(
        "select id::text,active,eligible from private.invite_people where code=$1",
    )
    .bind(code)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    if invite && (!active || !eligible) {
        return Err(BAD);
    }
    let current=sqlx::query_as::<_,(i32,bool)>("select revision,withdrawn from private.invite_edit
        where event_id=$1::text::uuid and event_version=$2 and recipient_id=$3::text::uuid for update")
        .bind(&id).bind(version).bind(&recipient).fetch_optional(&mut *db).await?;
    if let Some((revision, withdrawn)) = current {
        if withdrawn != invite && repeat(revision, expected) {
            return Ok(json!(true));
        }
        if revision != expected {
            return Err(STALE);
        }
        let sql = if invite {
            "update private.invite_edit set withdrawn=false,response='pending',invited_by=auth.uid(),revision=$4
             where event_id=$1::text::uuid and event_version=$2 and recipient_id=$3::text::uuid and revision=$5"
        } else {
            "update private.invite_edit set withdrawn=true,revision=$4
             where event_id=$1::text::uuid and event_version=$2 and recipient_id=$3::text::uuid and revision=$5"
        };
        let result = sqlx::query(sql)
            .bind(&id)
            .bind(version)
            .bind(&recipient)
            .bind(expected.checked_add(1).ok_or(BAD)?)
            .bind(expected)
            .execute(&mut *db)
            .await?;
        if result.rows_affected() != 1 {
            return Err(STALE);
        }
    } else {
        if !invite || expected != 0 {
            return Err(STALE);
        }
        // Serializable predicate locking protects the roster cap across concurrent additions.
        let roster=sqlx::query("select recipient_id from private.invite_edit where event_id=$1::text::uuid and event_version=$2 limit 100")
            .bind(&id).bind(version).fetch_all(&mut *db).await?;
        if roster.len() >= 100 {
            return Err(BAD);
        }
        sqlx::query(
            "insert into private.invite_edit(event_id,event_version,recipient_id,invited_by)
            values($1::text::uuid,$2,$3::text::uuid,auth.uid())",
        )
        .bind(&id)
        .bind(version)
        .bind(&recipient)
        .execute(&mut *db)
        .await?;
    }
    if invite {
        notify(db, &id, &recipient).await?
    }
    Ok(json!(true))
}
pub(super) async fn reply(db: &mut PgConnection, q: Reply) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    let expected = q.p_expected_revision;
    if expected < 1 || !matches!(q.p_response.as_str(), "accepted" | "tentative" | "declined") {
        return Err(BAD);
    }
    require_event(db, &id, version, false).await?;
    let (revision, response) = sqlx::query_as::<_, (i32, String)>(
        "select revision,response from private.invite_reply
        where event_id=$1::text::uuid and event_version=$2 for update",
    )
    .bind(&id)
    .bind(version)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if response == q.p_response && repeat(revision, expected) {
        return Ok(json!(true));
    }
    if revision != expected {
        return Err(STALE);
    }
    let changed=sqlx::query("update private.invite_reply set response=$3,revision=$4 where event_id=$1::text::uuid and event_version=$2 and revision=$5")
        .bind(&id).bind(version).bind(q.p_response).bind(expected.checked_add(1).ok_or(BAD)?).bind(expected).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    sqlx::query("update private.invite_seen set read_at=$2::text::timestamptz where resource_id=$1::text::uuid and read_at is null")
        .bind(&id).bind(utc(Timestamp::now())).execute(db).await?;
    Ok(json!(true))
}
