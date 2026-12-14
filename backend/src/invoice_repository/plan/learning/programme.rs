use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Rules = BTreeMap<i32, Value>;
fn decode_rules(raw: &str) -> Result<Rules> {
    serde_json::from_str(raw).map_err(|_| INVALID)
}
pub(super) async fn snapshot(db: &mut PgConnection) -> Result<(String, Value)> {
    let r=sqlx::query("select organisation_id::text,title,description,sequential,version::text,archived_at is not null as archived,path_rules::text
 from private.paths_selected where manager").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rules = decode_rules(r.try_get("path_rules")?)?
        .into_iter()
        .map(|(position, rule)| {
            json!({
            "position":position,"mode":rule["mode"],"requires":rule["positions"]
            })
        })
        .collect::<Vec<_>>();
    let steps:Vec<(Option<String>,Option<String>)>=sqlx::query_as(
 "select course_id::text,curriculum_course_id::text from private.paths_steps order by position")
 .fetch_all(&mut *db).await?;
    let curriculum: Option<Option<String>> = sqlx::query_scalar(
        "select curriculum::text from private.paths_curricula order by revision desc limit 1",
    )
    .fetch_optional(db)
    .await?;
    let mut curriculum = match curriculum.flatten() {
        Some(s) => serde_json::from_str::<Value>(&s).map_err(|_| INVALID)?,
        None => Value::Null,
    };
    if !curriculum.is_null() {
        let obj = curriculum.as_object_mut().ok_or(INVALID)?;
        obj.remove("revision");
        let by_course = obj.remove("steps").ok_or(INVALID)?;
        // An orphaned step retains its original curriculum course key.
        let entries = steps
            .iter()
            .map(|(_, key)| {
                key.as_deref()
                    .and_then(|k| by_course.get(k))
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .collect();
        obj.insert("steps".to_owned(), Value::Array(entries));
    }
    Ok((
        r.try_get("version")?,
        json!({
        "organisation_id":r.try_get::<String,_>("organisation_id")?,
        "title":r.try_get::<String,_>("title")?,"description":r.try_get::<String,_>("description")?,
        "sequential":r.try_get::<bool,_>("sequential")?,"archived":r.try_get::<bool,_>("archived")?,
        "course_ids":steps.into_iter().map(|x|x.0).collect::<Vec<_>>(),
        "path_rules":rules,"curriculum":curriculum
        }),
    ))
}

async fn version(db: &mut PgConnection) -> Result<i32> {
    sqlx::query_scalar("select version::int from private.paths_selected where manager")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn save(
    db: &mut PgConnection,
    target: Option<String>,
    org: &str,
    next: &Value,
    changes: &Value,
) -> Result<String> {
    let steps = next["course_ids"].as_array().ok_or(BAD)?;
    if !(2..=30).contains(&steps.len()) {
        return Err(BAD);
    }
    let mut ids = Vec::new();
    for course in steps {
        if course.is_null() && changes.get("course_ids").is_none() {
            ids.push(None)
        } else {
            ids.push(Some(id(course.as_str().ok_or(BAD)?)?))
        }
    }
    let write_base = target.is_none()
        || [
            "title",
            "description",
            "sequential",
            "course_ids",
            "archived",
        ]
        .iter()
        .any(|k| changes.get(*k).is_some());
    let (target, rev) = match target {
        Some(key) => (key, version(db).await?),
        None => (
            sqlx::query_scalar::<_, String>("select gen_random_uuid()::text")
                .fetch_one(&mut *db)
                .await?,
            0,
        ),
    };
    if write_base {
        let result = call(
            db,
            "save_learning_program",
            json!({
            "p_program_id":target,"p_organisation_id":org,"p_title":next["title"],
            "p_description":next["description"].as_str().unwrap_or(""),
            "p_sequential":next["sequential"].as_bool().unwrap_or(false),
            "p_course_ids":ids,"p_archived":next["archived"].as_bool().unwrap_or(false),
            "p_expected_version":rev
            }),
        )
        .await?;
        if result.as_str() != Some(target.as_str()) {
            return Err(INVALID);
        }
    }
    set_target(db, &target).await?;
    if let Some(portable) = changes.get("curriculum") {
        let native = convert(portable.clone(), &ids)?;
        let rev = version(db).await?;
        call(
            db,
            "configure_learning_program_curriculum",
            json!({
            "p_program_id":target,"p_curriculum":native,"p_expected_version":rev
            }),
        )
        .await?;
    }
    if let Some(paths) = changes.get("path_rules") {
        let rules = encode_rules(paths)?;
        update_rules(db, &target, rules).await?;
    }
    Ok(target)
}
fn convert(mut value: Value, ids: &[Option<String>]) -> Result<Value> {
    if value.is_null() {
        return Ok(value);
    }
    let obj = value.as_object_mut().ok_or(BAD)?;
    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "overview" | "steps" | "elective_count"))
    {
        return Err(BAD);
    }
    let steps = obj.remove("steps").ok_or(BAD)?;
    let steps = steps.as_array().ok_or(BAD)?;
    if steps.len() != ids.len() {
        return Err(BAD);
    }
    let mut by_course = json!({});
    for (key, step) in ids.iter().zip(steps) {
        by_course[key.as_deref().ok_or(BAD)?] = step.clone();
    }
    obj.insert("steps".to_owned(), by_course);
    Ok(value)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    position: i32,
    mode: String,
    requires: Vec<i32>,
}
fn encode_rules(paths: &Value) -> Result<Rules> {
    let rules: Vec<Rule> = serde_json::from_value(paths.clone()).map_err(|_| BAD)?;
    if rules.len() > 29 {
        return Err(BAD);
    }
    let mut out = Rules::new();
    for rule in rules {
        if !(2..=30).contains(&rule.position)
            || !matches!(rule.mode.as_str(), "all" | "any")
            || !(1..=29).contains(&rule.requires.len())
            || rule.requires.iter().any(|d| !(1..=29).contains(d))
            || out.contains_key(&rule.position)
        {
            return Err(BAD);
        }
        out.insert(
            rule.position,
            json!({"mode":rule.mode,"positions":rule.requires}),
        );
    }
    Ok(out)
}
async fn update_rules(db: &mut PgConnection, target: &str, rules: Rules) -> Result<()> {
    let raw: String =
        sqlx::query_scalar("select path_rules::text from private.paths_selected where manager")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let old = decode_rules(&raw)?;
    let positions: BTreeSet<_> = old.keys().chain(rules.keys()).copied().collect();
    for pos in positions {
        if old.get(&pos) == rules.get(&pos) {
            continue;
        }
        let (mode, requires) = match rules.get(&pos) {
            Some(r) => (r["mode"].as_str().ok_or(INVALID)?, r["positions"].clone()),
            None => ("all", json!([])),
        };
        let rev = version(db).await?;
        call(db,"set_learning_program_prerequisite",json!({
 "p_program_id":target,"p_position":pos,"p_mode":mode,"p_requires":requires,"p_expected_version":rev
 })).await?;
    }
    Ok(())
}
