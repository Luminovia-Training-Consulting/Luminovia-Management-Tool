//! Copy only a lesson from the current revision. Never copy a source share ID
//! into another course, even when both courses have the same organisation.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_run_id: String,
    p_search: Option<String>,
    #[serde(default)]
    p_offset: i32,
    p_source_run_id: Option<String>,
    p_source_version: Option<i32>,
    p_lesson_id: Option<String>,
}
pub(super) async fn catalogue(db: &mut PgConnection, p: Search) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if !a.staff || !a.premium {
        return Err(DENIED);
    }
    let search = p
        .p_search
        .unwrap_or_default()
        .trim_matches(' ')
        .to_lowercase();
    check(
        search.chars().count() <= 150
            && !search.contains('\0')
            && (0..=10000).contains(&p.p_offset),
    )?;
    match (p.p_source_run_id, p.p_source_version, p.p_lesson_id) {
        (None, None, None) => list(db, &search, p.p_offset).await,
        (Some(source), Some(version), Some(lesson))
            if version > 0 && p.p_offset == 0 && search.is_empty() =>
        {
            pick(db, &a.run, &id(&source)?, version, &id(&lesson)?).await
        }
        _ => Err(BAD),
    }
}
async fn list(db: &mut PgConnection, search: &str, offset: i32) -> Result<Value> {
    let rows=sqlx::query("select s.id::text,s.title as course,s.version,m.value->>'title' as module_title,l.value->>'title' as title,l.value->>'id' as lesson_id
 from private.materials_sources s cross join lateral jsonb_array_elements(s.content->'modules') m(value)
 cross join lateral jsonb_array_elements(m.value->'lessons') l(value)
 where m.value->'archived' is distinct from 'true'::jsonb and l.value->'archived' is distinct from 'true'::jsonb
 and (strpos(lower(s.title),$1)>0 or strpos(lower(m.value->>'title'),$1)>0 or strpos(lower(l.value->>'title'),$1)>0)
 order by course,module_title,title,s.id,lesson_id limit 21 offset $2")
 .bind(search).bind(offset).fetch_all(db).await?;
    let next = (rows.len() > 20 && offset <= 9980).then_some(offset + 20);
    let mut items = Vec::new();
    for r in rows.iter().take(20) {
        items.push(json!({"source_run_id":r.try_get::<&str,_>("id")?,"course_title":r.try_get::<&str,_>("course")?,
 "source_version":r.try_get::<i32,_>("version")?,"module_title":r.try_get::<&str,_>("module_title")?,
 "title":r.try_get::<&str,_>("title")?,"lesson_id":r.try_get::<&str,_>("lesson_id")?}));
    }
    Ok(json!({"items":items,"next_offset":next}))
}
async fn pick(
    db: &mut PgConnection,
    run: &str,
    source: &str,
    version: i32,
    lesson_id: &str,
) -> Result<Value> {
    let (current, text): (Option<i32>, Option<String>) = sqlx::query_as(
        "select version,content::text from private.materials_sources where id=$1::text::uuid",
    )
    .bind(source)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if current != Some(version) {
        return Err(CONFLICT);
    }
    let content = decode(&text.ok_or(INVALID)?)?;
    let mut lesson = content["modules"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|m| m["archived"] != true)
        .flat_map(|m| m["lessons"].as_array().into_iter().flatten())
        .find(|l| {
            l["archived"] != true
                && l["id"]
                    .as_str()
                    .is_some_and(|k| k.eq_ignore_ascii_case(lesson_id))
        })
        .cloned()
        .ok_or(DENIED)?;
    let refs: Vec<String> = lesson
        .get("material_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let matches: Vec<(String, String)> = sqlx::query_as(
        "select distinct on(s.id) s.id::text,d.id::text from private.materials_resources s
 join private.materials_resources d on d.version_id=s.version_id and d.run_id=$1::text::uuid
 where s.run_id=$2::text::uuid and s.id=any($3::text[]::uuid[]) order by s.id,d.id",
    )
    .bind(run)
    .bind(source)
    .bind(&refs)
    .fetch_all(db)
    .await?;
    let map: BTreeMap<_, _> = matches.into_iter().collect();
    let mut seen = BTreeSet::new();
    let target: Vec<_> = refs
        .iter()
        .filter_map(|s| map.get(s))
        .filter(|s| seen.insert(*s))
        .collect();
    lesson.as_object_mut().ok_or(INVALID)?.remove("archived");
    lesson["material_ids"] = json!(target);
    Ok(json!({"lesson":lesson}))
}
