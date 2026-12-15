use super::*;
use std::collections::BTreeSet;
const QUIZ_FIELDS: [&str; 3] = ["questions", "pass_percent", "max_attempts"];

pub(super) async fn quiz(db: &mut PgConnection, run: &str) -> Result<Value> {
    let r=sqlx::query("select version,questions::text,pass_percent::int,max_attempts::int,published,sourced,pooled from private.plan_tool_quiz").fetch_optional(db).await?.ok_or(DENIED)?;
    let version = r.try_get::<Option<i32>, _>("version")?.unwrap_or_default();
    let published = r.try_get::<Option<bool>, _>("published")?.unwrap_or(false);
    let writable =
        !published && !r.try_get::<bool, _>("sourced")? && !r.try_get::<bool, _>("pooled")?;
    let editable = if writable && version > 0 {
        json!(QUIZ_FIELDS)
    } else {
        json!([])
    };
    let questions = decode(r.try_get::<Option<&str>, _>("questions")?.unwrap_or("[]"))?;
    Ok(
        json!({"id":run,"revision":version.to_string(),"values":{"questions":questions,"pass_percent":r.try_get::<Option<i32>,_>("pass_percent")?.unwrap_or(80),"max_attempts":r.try_get::<Option<i32>,_>("max_attempts")?.unwrap_or(3),"published":published,"can_update":writable},"editable":editable}),
    )
}

pub(super) async fn quiz_change(
    db: &mut PgConnection,
    run: &str,
    doc: &Value,
    patch: &Value,
) -> Result<()> {
    let before = &doc["values"];
    if before["can_update"] != true {
        return Err(STALE);
    }
    ensure_keys(patch, &QUIZ_FIELDS)?;
    let mut proposed = json!({});
    for k in QUIZ_FIELDS {
        proposed[k] = patch.get(k).unwrap_or(&before[k]).clone();
    }
    if !proposed["pass_percent"]
        .as_u64()
        .is_some_and(|n| (50..=100).contains(&n))
        || !proposed["max_attempts"]
            .as_u64()
            .is_some_and(|n| (1..=10).contains(&n))
    {
        return Err(BAD);
    }
    let questions = proposed["questions"]
        .as_array_mut()
        .filter(|v| (1..=20).contains(&v.len()))
        .ok_or(BAD)?;
    for q in questions {
        *q = assessments::bank::item(q)?;
    }
    if QUIZ_FIELDS.iter().any(|k| proposed[*k] != before[*k]) {
        proposed["published"] = json!(false);
        call(db,"course_workspace_action",json!({"p_run_id":run,"p_action":"quiz_config","p_payload":proposed,"p_expected_version":revision(doc)?})).await?;
    }
    Ok(())
}

pub(super) async fn curriculum(db: &mut PgConnection, run: &str) -> Result<Value> {
    let version=crate::invoice_repository::ordered_rows::number(db,sqlx::query(
        "select version::int from private.materials_revisions where exists(select from private.plan_tool_editors)"
    )).await?;
    let r=sqlx::query("select p.version published,p.content::text active,d.version draft,d.content::text proposed,d.state
        from private.plan_tool_editors a left join private.materials_revisions p on p.version=$1
        left join private.materials_draft d on true").bind(version).fetch_optional(db).await?.ok_or(DENIED)?;
    let posted = r
        .try_get::<Option<i32>, _>("published")?
        .unwrap_or_default();
    let draft = r.try_get::<Option<i32>, _>("draft")?.unwrap_or_default();
    let state = r
        .try_get::<Option<&str>, _>("state")?
        .filter(|s| *s != "cancelled");
    let content = r
        .try_get::<Option<&str>, _>("proposed")?
        .or(r.try_get::<Option<&str>, _>("active")?)
        .map(decode)
        .transpose()?
        .unwrap_or_else(|| json!({"modules":[]}));
    let editable = if matches!(state, Some("requested" | "approved" | "scheduled")) {
        json!([])
    } else {
        json!(["content"])
    };
    Ok(
        json!({"id":run,"revision":format!("{posted}:{draft}"),"editable":editable,"values":{"content":content,"published_version":posted,"draft_version":draft,"review_state":state}}),
    )
}

fn references(content: &Value) -> BTreeSet<&str> {
    let mut ids = BTreeSet::new();
    for module in content["modules"].as_array().into_iter().flatten() {
        for lesson in module["lessons"].as_array().into_iter().flatten() {
            for link in lesson["material_ids"].as_array().into_iter().flatten() {
                if let Some(key) = link.as_str() {
                    ids.insert(key);
                }
            }
        }
    }
    ids
}

pub(super) async fn curriculum_change(
    db: &mut PgConnection,
    run: &str,
    doc: &Value,
    patch: &Value,
) -> Result<()> {
    if doc["editable"] == json!([]) {
        return Err(STALE);
    }
    ensure_keys(patch, &["content"])?;
    let proposed = &patch["content"];
    materials::validate::curriculum(proposed)?;
    let before = &doc["values"];
    let original = references(&before["content"]);
    let added: Vec<String> = references(proposed)
        .difference(&original)
        .map(|key| id(key))
        .collect::<Result<_>>()?;
    if !added.is_empty() {
        let available = sqlx::query_scalar::<_, String>(
            "select requested.id::text from unnest($1::text[]::uuid[]) requested(id)
            where exists(select from private.plan_tool_shares s where s.id=requested.id)",
        )
        .bind(&added)
        .fetch_all(&mut *db)
        .await?;
        if available
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != added.len()
        {
            return Err(DENIED);
        }
    }
    if before["draft_version"] == 0 || *proposed != before["content"] {
        call(db,"course_content_action",json!({"p_run_id":run,"p_action":"save_draft","p_payload":{"content":proposed,"published_version":before["published_version"],"draft_version":before["draft_version"]}})).await?;
    }
    Ok(())
}
