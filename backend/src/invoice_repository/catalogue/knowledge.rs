use super::*;
use crate::invoice_repository::{
    period::{bounded, stamp},
    records::instant,
};
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kind {
    p_kind: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: Option<String>,
    p_kind: String,
    p_slug: String,
    p_label_de: String,
    p_label_en: String,
    #[serde(default)]
    p_archived: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    p_search: Option<String>,
    #[serde(default)]
    p_kind: String,
    #[serde(default)]
    p_include_archived: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Topic {
    p_id: Option<String>,
    p_payload: Value,
    #[serde(default)]
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Archive {
    p_id: String,
    p_archived: bool,
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Qualify {
    p_job_id: String,
    p_lecturer_id: String,
    p_state: String,
    p_reason: String,
}
pub(super) async fn access(db: &mut PgConnection, _: account::Empty) -> Result<Value> {
    let r = sqlx::query("select staff,moderator,wiki from private.knowledge_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(
        json!({"can_author":flag(&r,"staff")?,"can_publish_wiki":flag(&r,"wiki")?,"can_moderate_forum":flag(&r,"moderator")?}),
    )
}
pub(super) async fn categories(db: &mut PgConnection, p: Kind) -> Result<Value> {
    let rows=bounded(sqlx::query("select id::text,slug,label_de,label_en,archived from private.knowledge_categories where kind=$1 order by label_de,id limit 50001").bind(&p.p_kind).fetch_all(db).await?)?;
    Ok(Value::Array(rows.iter().map(|r|Ok(json!({"id":text(r,"id")?,"kind":p.p_kind,"slug":text(r,"slug")?,"label_de":text(r,"label_de")?,
 "label_en":text(r,"label_en")?,"archived":flag(r,"archived")?}))).collect::<Result<_>>()?))
}
fn label(s: &str) -> Result<&str> {
    let clean = s.trim();
    if s.chars().any(char::is_control) || !(1..=120).contains(&clean.chars().count()) {
        return Err(BAD);
    }
    Ok(clean)
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    actor(db, None, true, false).await?;
    let rights = access(db, account::Empty {}).await?;
    if !match p.p_kind.as_str() {
        "forum" => rights["can_moderate_forum"] == true,
        "wiki" => rights["can_publish_wiki"] == true,
        _ => false,
    } {
        return Err(DENIED);
    }
    if p.p_slug.len() > 80
        || p.p_slug.split('-').any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    {
        return Err(BAD);
    }
    let (de, en) = (label(&p.p_label_de)?, label(&p.p_label_en)?);
    let key = if let Some(value) = p.p_id {
        sqlx::query_scalar::<_,String>(crate::invoice_repository::business_activity::REVIEWED_UPDATED_KNOWLEDGE_WRITE_CATEGORIES)
 .bind(&p.p_slug).bind(de).bind(en).bind(p.p_archived).bind(&p.p_kind).bind(id(&value)?).fetch_optional(&mut *db).await?.ok_or(BAD)?
    } else {
        sqlx::query_scalar::<_, String>(
            crate::invoice_repository::business_activity::CREATED_KNOWLEDGE_WRITE_CATEGORIES,
        )
        .bind(&p.p_slug)
        .bind(de)
        .bind(en)
        .bind(p.p_archived)
        .bind(&p.p_kind)
        .fetch_one(&mut *db)
        .await?
    };
    audit(db, &key, "knowledge.category_saved", json!({})).await?;
    Ok(json!(key))
}
pub(super) async fn catalogue(db: &mut PgConnection, p: Filter) -> Result<Value> {
    let search = p.p_search.unwrap_or_default();
    if search.chars().count() > 120
        || !matches!(p.p_kind.as_str(), "" | "topic" | "tool" | "language")
    {
        return Err(BAD);
    }
    if p.p_include_archived {
        editor(db).await?
    }
    let needle = search.to_lowercase();
    let mut items = Vec::new();
    let mut keys = Vec::new();
    let mut after: Option<String> = None;
    let mut cursor: Option<String> = None;
    loop {
        let rows=sqlx::query("select id::text,label_de,label_en,kind,parent_id::text,aliases,archived_at::text,version,description_de,description_en
 from private.knowledge_topics t where ($1 or archived_at is null) and ($2='' or kind=$2)
 and ($3::text is null or (label_de,t.id)>($3,$4::text::uuid)) order by label_de,t.id limit 500")
 .bind(p.p_include_archived).bind(&p.p_kind).bind(&after).bind(&cursor)
 .fetch_all(&mut *db).await?;
        for r in &rows {
            let de = text(r, "label_de")?;
            let en = text(r, "label_en")?;
            let aliases = r.try_get::<Vec<String>, _>("aliases")?;
            if !needle.is_empty()
                && ![de, en]
                    .into_iter()
                    .chain(aliases.iter().map(String::as_str))
                    .any(|s| s.to_lowercase().contains(&needle))
            {
                continue;
            }
            let key = text(r, "id")?;
            keys.push(key.to_owned());
            items.push(json!({"id":key,"label_de":de,"label_en":en,"kind":text(r,"kind")?,"parent_id":r.try_get::<Option<&str>,_>("parent_id")?,
 "aliases":aliases,"archived_at":r.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?,"version":r.try_get::<i32,_>("version")?,
 "description_de":text(r,"description_de")?,"description_en":text(r,"description_en")?}));
            if keys.len() == 500 {
                break;
            }
        }
        if rows.len() < 500 || keys.len() == 500 {
            break;
        }
        let tail = rows.last().ok_or(INVALID)?;
        after = Some(text(tail, "label_de")?.to_owned());
        cursor = Some(text(tail, "id")?.to_owned());
    }
    let mut related: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if !keys.is_empty() {
        for (topic,key,title) in bounded(sqlx::query_as::<_,(String,String,String)>("select topic_id::text,id::text,title from private.knowledge_courses where topic_id=any($1::text[]::uuid[]) order by title,id limit 50001").bind(&keys).fetch_all(db).await?)?{
 related.entry(topic).or_default().push(json!({"id":key,"title":title}));
 }
    }
    for (item, key) in items.iter_mut().zip(keys) {
        item["related_courses"] = Value::Array(related.remove(&key).unwrap_or_default());
    }
    Ok(Value::Array(items))
}
async fn editor(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.knowledge_actor where editor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn lock(db: &mut PgConnection) -> Result<()> {
    actor(db, None, true, false).await?;
    editor(db).await?;
    crate::invoice_repository::context_dao::Lock::key("portal-taxonomy")
        .acquire(&mut *db)
        .await?;
    // Interoperate with direct writers that take the same relation lock.
    sqlx::query("lock table private.taxonomy_change_lock in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}
fn aliases(v: Option<&Value>) -> Result<Vec<String>> {
    let Some(values) = v else { return Ok(vec![]) };
    let values = values.as_array().ok_or(BAD)?;
    if values.len() > 20 {
        return Err(BAD);
    }
    let mut unique = BTreeMap::new();
    for value in values {
        let name = label(value.as_str().ok_or(BAD)?)?;
        let current = unique.entry(name.to_lowercase()).or_insert(name);
        if name < *current {
            *current = name;
        }
    }
    Ok(unique.into_values().map(str::to_owned).collect())
}
pub(super) async fn edit(db: &mut PgConnection, p: Topic) -> Result<Value> {
    let v = &p.p_payload;
    fields(
        v,
        &[
            "label_de",
            "label_en",
            "kind",
            "parent_id",
            "aliases",
            "description_de",
            "description_en",
        ],
    )?;
    let key = p.p_id.as_deref().map(id).transpose()?;
    let de = label(string(v, "label_de", 256)?)?;
    let en = label(string(v, "label_en", 256)?)?;
    let kind = string(v, "kind", 12)?;
    if !matches!(kind, "topic" | "tool" | "language") {
        return Err(BAD);
    }
    let parent = optional_id(v, "parent_id")?;
    let list = aliases(v.get("aliases"))?;
    let description = |k: &str| {
        if v.get(k).is_some() {
            string(v, k, 4000)
        } else {
            Ok("")
        }
    };
    let (german, english) = (
        description("description_de")?,
        description("description_en")?,
    );
    lock(db).await?;
    let all=bounded(sqlx::query("select id::text,label_de,parent_id::text,kind,archived_at is null active from private.knowledge_write_topics order by id limit 50001 for update")
 .fetch_all(&mut *db).await?)?;
    let mut parents = BTreeMap::new();
    let folded = de.to_lowercase();
    for r in &all {
        let other = text(r, "id")?;
        if Some(other) != key.as_deref()
            && text(r, "kind")? == kind
            && text(r, "label_de")?.trim().to_lowercase() == folded
        {
            return Err(STALE);
        }
        parents.insert(
            other,
            (
                r.try_get::<Option<&str>, _>("parent_id")?,
                flag(r, "active")?,
            ),
        );
    }
    crate::invoice_repository::taxonomy::hierarchy(
        &parents,
        key.as_deref(),
        parent.as_deref(),
        false,
    )?;
    let (saved, event) = if let Some(key) = key {
        let revision = p.p_version.checked_add(1).ok_or(STALE)?;
        sqlx::query(
            crate::invoice_repository::taxonomy::arm(db, crate::invoice_repository::business_activity::REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS).await?,
        )
        .bind(de)
        .bind(en)
        .bind(kind)
        .bind(parent)
        .bind(list)
        .bind(german)
        .bind(english)
        .bind(revision)
        .bind(&key)
        .bind(p.p_version)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
        (key, "taxonomy.updated")
    } else {
        if p.p_version != 0 {
            return Err(STALE);
        }
        let k = sqlx::query_scalar::<_, String>(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::CREATED_KNOWLEDGE_WRITE_TOPICS,
            )
            .await?,
        )
        .bind(de)
        .bind(en)
        .bind(kind)
        .bind(parent)
        .bind(list)
        .bind(german)
        .bind(english)
        .bind(crate::invoice_repository::request_keys::fresh()?)
        .fetch_one(&mut *db)
        .await?;
        (k, "taxonomy.created")
    };
    audit(db, &saved, event, json!({"previous_version":p.p_version})).await?;
    Ok(json!(saved))
}
pub(super) async fn archive(db: &mut PgConnection, p: Archive) -> Result<Value> {
    let key = id(&p.p_id)?;
    lock(db).await?;
    let old=sqlx::query_scalar::<_,bool>("select archived_at is not null from private.knowledge_write_topics where id=$1::text::uuid and version=$2 for update")
 .bind(&key).bind(p.p_version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    if old != p.p_archived {
        let rows = bounded(sqlx::query("select id::text,parent_id::text,archived_at is null active from private.knowledge_write_topics order by id limit 50001 for update")
            .fetch_all(&mut *db).await?)?;
        let mut tree = BTreeMap::new();
        for row in &rows {
            tree.insert(
                text(row, "id")?,
                (
                    row.try_get::<Option<&str>, _>("parent_id")?,
                    flag(row, "active")?,
                ),
            );
        }
        let (parent, _) = *tree.get(key.as_str()).ok_or(STALE)?;
        crate::invoice_repository::taxonomy::hierarchy(&tree, Some(&key), parent, p.p_archived)?;
        sqlx::query(
            crate::invoice_repository::taxonomy::arm(db, crate::invoice_repository::business_activity::REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS_2).await?,
        )
        .bind(&key)
        .bind(p.p_archived.then(|| utc(Timestamp::now())))
        .bind(p.p_version.checked_add(1).ok_or(STALE)?)
        .fetch_one(&mut *db)
        .await?;
        audit(
            db,
            &key,
            if p.p_archived {
                "taxonomy.archived"
            } else {
                "taxonomy.restored"
            },
            json!({"previous_version":p.p_version}),
        )
        .await?;
    }
    Ok(Value::Null)
}
pub(super) async fn qualify(db: &mut PgConnection, p: Qualify) -> Result<Value> {
    let job = id(&p.p_job_id)?;
    let teacher = id(&p.p_lecturer_id)?;
    let state = p.p_state.as_str();
    let reason = p.p_reason.trim();
    if !matches!(state, "qualified" | "completed" | "revoked")
        || !(5..=1000).contains(&reason.chars().count())
        || reason.contains('\0')
    {
        return Err(BAD);
    }
    let a = actor(db, Some(&teacher), true, false).await?;
    if !flag(&a, "verify")? || !flag(&a, "courses")? || !flag(&a, "jobs")? {
        return Err(DENIED);
    }
    {
        use crate::invoice_repository::context_dao::{Lock, Marker};
        Lock::key(&teacher)
            .with(db, [Marker::text("luminovia.module_job", &job)])
            .await?;
    }
    let module = sqlx::query(
        "select organisation_id::text,module_key,teacher from private.knowledge_module",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    if state != "revoked" && !flag(&module, "teacher")? {
        return Err(DENIED);
    }
    let previous = sqlx::query_scalar::<_, String>(
        "select state from private.knowledge_write_qualifications for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    if state == "completed" {
        if matches!(previous.as_deref(), None | Some("revoked")) {
            return Err(BAD);
        }
        let mut completed = BTreeMap::new();
        let now = Timestamp::now();
        for (claim, end) in bounded(
            sqlx::query_as::<_, (String, String)>(
                "select id::text,ends_at::text from private.knowledge_activity limit 50001",
            )
            .fetch_all(&mut *db)
            .await?,
        )? {
            *completed.entry(claim).or_insert(true) &= stamp(&end)? <= now;
        }
        if !completed.into_values().any(|b| b) {
            return Err(BAD);
        }
    }
    if previous.as_deref() != Some(state) {
        if previous.is_some() {
            sqlx::query(
                "update private.knowledge_write_qualifications set state=$1 returning state",
            )
            .bind(state)
            .fetch_one(&mut *db)
            .await?;
        } else {
            sqlx::query("insert into private.knowledge_write_qualifications(organisation_id,module_key,lecturer_id,state) values($1::text::uuid,$2,$3::text::uuid,$4)")
 .bind(text(&module,"organisation_id")?).bind(text(&module,"module_key")?).bind(&teacher).bind(state).execute(&mut *db).await?;
        }
        audit(
            db,
            &job,
            "training_block.module_qualification",
            json!({"lecturer_id":teacher,"previous_state":previous,"state":state,"reason":reason}),
        )
        .await?;
    }
    Ok(json!({"state":state}))
}
