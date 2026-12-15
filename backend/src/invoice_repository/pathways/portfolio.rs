use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    p_course_id: Option<String>,
    p_entry_id: Option<String>,
    #[serde(default)]
    p_export: bool,
    #[serde(default)]
    p_offset: i32,
}
type Links = HashMap<(String, i32), Vec<Value>>;
async fn evidence(db: &mut PgConnection, ids: &[String]) -> Result<Links> {
    let mut files = Links::new();
    if ids.is_empty() {
        return Ok(files);
    }
    for r in sqlx::query("select entry_id::text,revision::int,version_id::text,original_name from private.paths_evidence where entry_id=any($1::text[]::uuid[]) order by original_name,version_id")
 .bind(ids).fetch_all(db).await?{
 files.entry((text(&r,"entry_id")?,r.try_get("revision")?)).or_default()
 .push(json!({"version_id":text(&r,"version_id")?,"name":text(&r,"original_name")?}));
 }
    Ok(files)
}
fn item(r: &PgRow, files: &Links) -> Result<Value> {
    let revision = r.try_get::<i32, _>("revision")?;
    let key = (text(r, "entry_id")?, revision);
    let links = files.get(&key).map_or(&[][..], Vec::as_slice);
    Ok(
        json!({"revision":revision,"title":text(r,"title")?,"body":text(r,"body")?,"reflection":parse(&text(r,"reflection")?)?,"evidence":links}),
    )
}
async fn inbox(db: &mut PgConnection, course: String, offset: i32) -> Result<Value> {
    sqlx::query("select set_config('luminovia.path_course',$1,true)")
        .bind(&course)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "select run from private.paths_teachers where run=$1::text::uuid and teacher=auth.uid()",
    )
    .bind(course)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut rows=sqlx::query("select id::text,entry_id::text,revision::int,title,body,reflection::text,shared_at::text,display_name from private.paths_shared s order by s.shared_at desc,s.id offset $1 limit 21")
 .bind(offset).fetch_all(&mut *db).await?;
    let more = rows.len() > 20;
    rows.truncate(20);
    let ids = rows
        .iter()
        .map(|r| text(r, "entry_id"))
        .collect::<Result<Vec<_>>>()?;
    let files = evidence(db, &ids).await?;
    let mut shares = Vec::new();
    for r in rows {
        let mut value = item(&r, &files)?;
        value["id"] = json!(text(&r, "id")?);
        value["shared_at"] = json!(instant(&text(&r, "shared_at")?)?);
        value["learner"] = json!(text(&r, "display_name")?);
        shares.push(value);
    }
    Ok(json!({"shares":shares,"has_more":more}))
}
pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    actor(db).await?;
    if q.p_offset < 0 {
        return Err(BAD);
    }
    if let Some(course) = q.p_course_id {
        if q.p_export || q.p_entry_id.is_some() {
            return Err(BAD);
        }
        return inbox(db, id(&course)?, q.p_offset).await;
    }
    let entry = q.p_entry_id.as_deref().map(id).transpose()?;
    let full = q.p_export || entry.is_some();
    // Pick each entry's head by revision, then sort the entries by that
    // revision's timestamp. A backdated edit still supersedes an older revision.
    let selected=super::super::ordered_rows::first(db,sqlx::query("select e.id::text,e.archived_at::text,e.state_revision::int,v.revision::int,v.created_at::text
        from private.paths_entries e join private.paths_history v on v.entry_id=e.id
        where ($1::text is null or e.id=$1::text::uuid) order by e.id,v.revision desc").bind(&entry)).await?;
    let mut headers = Vec::with_capacity(selected.len());
    for row in selected {
        let at = super::super::period::stamp(row.try_get("created_at")?)?;
        headers.push((std::cmp::Reverse(at), text(&row, "id")?, row));
    }
    headers.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    if entry.is_some() && headers.is_empty() {
        return Err(DENIED);
    }
    let ids = headers
        .iter()
        .map(|(_, key, _)| key.clone())
        .collect::<Vec<_>>();
    let heads = headers
        .iter()
        .map(|(_, _, row)| row.try_get::<i32, _>("revision"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let files = evidence(db, &ids).await?;
    let mut history: HashMap<String, Vec<Value>> = HashMap::new();
    for r in sqlx::query("select h.entry_id::text,h.revision::int,h.title,h.body,h.reflection::text,h.created_at::text from private.paths_history h
 join unnest($1::text[]::uuid[],$3::int[]) chosen(entry_id,revision) on chosen.entry_id=h.entry_id
 where ($2 or h.revision=chosen.revision)
 order by h.revision desc").bind(&ids).bind(full).bind(heads).fetch_all(&mut *db).await?{
 let mut version=item(&r,&files)?;
 version["created_at"]=json!(instant(&text(&r,"created_at")?)?);
 history.entry(text(&r,"entry_id")?).or_default().push(version);
 }
    let mut shares: HashMap<String, Vec<Value>> = HashMap::new();
    for r in sqlx::query("select id::text,entry_id::text,revision::int,shared_at::text,revoked_at::text,title,display_name from private.paths_shares s where entry_id=any($1::text[]::uuid[]) order by s.shared_at desc,s.id")
 .bind(&ids).fetch_all(&mut *db).await?{
 shares.entry(text(&r,"entry_id")?).or_default().push(json!({
 "id":text(&r,"id")?,"revision":r.try_get::<i32,_>("revision")?,"shared_at":instant(&text(&r,"shared_at")?)?,
 "revoked_at":optional(&r,"revoked_at")?.as_deref().map(instant).transpose()?,"course":optional(&r,"title")?,"teacher":optional(&r,"display_name")?}));
 }
    let mut entries = Vec::new();
    for (_, key, r) in headers {
        let versions = history.remove(&key).ok_or(INVALID)?;
        let current = versions.first().ok_or(INVALID)?.clone();
        entries.push(json!({"id":key,"archived_at":optional(&r,"archived_at")?.as_deref().map(instant).transpose()?,
 "state_revision":r.try_get::<i32,_>("state_revision")?,"current":current,"history":full.then_some(versions),"shares":shares.remove(&key).unwrap_or_default()}));
    }
    let mut targets = Vec::new();
    if !full {
        for r in sqlx::query("select l.run::text,l.title,t.teacher::text,t.display_name from private.paths_learners l join private.paths_teachers t using(run)
 where l.learner=auth.uid() and t.teacher<>auth.uid() order by l.title,t.display_name,l.run").fetch_all(db).await?{
 targets.push(json!({"course_id":text(&r,"run")?,"course":text(&r,"title")?,"teacher_id":text(&r,"teacher")?,"teacher":text(&r,"display_name")?}));
 }
    }
    Ok(json!({"entries":entries,"targets":targets}))
}
