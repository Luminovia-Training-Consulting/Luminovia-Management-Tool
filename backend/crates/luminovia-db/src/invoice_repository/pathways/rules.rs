use super::edit::*;
use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetLearningProgramPrerequisiteInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rule {
    p_program_id: String,
    p_position: i32,
    p_mode: String,
    p_requires: Vec<i32>,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ConfigureLearningProgramCurriculumInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Curriculum {
    p_program_id: String,
    p_curriculum: Value,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetLearningProgramPathExceptionInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exception {
    p_program_id: String,
    p_participant_id: String,
    p_position: i32,
    p_active: bool,
    p_reason: String,
    p_expected_revision: i32,
}
async fn revision(db: &mut PgConnection, p: &PgRow, expected: i32) -> Result<i32> {
    if p.try_get::<i32, _>("version")? != expected
        || flag(p, "archived")?
        || has_members(db).await?
    {
        return Err(STALE);
    }
    expected.checked_add(1).ok_or(STALE)
}
pub(super) async fn rule(db: &mut PgConnection, mut q: Rule) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    q.p_requires.sort_unstable();
    if q.p_expected_version < 1
        || !(2..=30).contains(&q.p_position)
        || !matches!(q.p_mode.as_str(), "all" | "any")
        || q.p_requires.len() > 29
        || q.p_requires.windows(2).any(|w| w[0] == w[1])
        || q.p_requires.iter().any(|i| !(1..q.p_position).contains(i))
    {
        return Err(BAD);
    }
    let p = begin(db, &pid, "", "").await?.ok_or(DENIED)?;
    lock_scope(db, false).await?;
    let courses: BTreeMap<_, _> = steps(db).await?.into_iter().collect();
    if !courses.contains_key(&q.p_position)
        || q.p_requires
            .iter()
            .any(|i| courses.get(i).is_none_or(Option::is_none))
    {
        return Err(BAD);
    }
    let old = parse(&text(&p, "path_rules")?)?;
    let mut rules = old.clone();
    let key = q.p_position.to_string();
    if q.p_requires.is_empty() {
        rules.as_object_mut().ok_or(INVALID)?.remove(&key);
    } else {
        rules[key] = json!({"mode":q.p_mode,"positions":q.p_requires});
    }
    if old == rules {
        return Ok(Value::Null);
    }
    let next = revision(db, &p, q.p_expected_version).await?;
    update_program(
        db,
        &pid,
        q.p_expected_version,
        next,
        Change::Rules(rules.to_string()),
    )
    .await?;
    audit(
        db,
        &pid,
        "learning.program.prerequisite_changed",
        json!({"position":q.p_position,"mode":q.p_mode,"requires":q.p_requires,"version":next}),
    )
    .await?;
    Ok(Value::Null)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    overview: String,
    steps: HashMap<String, Module>,
    elective_count: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    objectives: String,
    remediation: String,
    required: bool,
}
fn validate(definition: &Value, steps: &[(i32, Option<String>)]) -> Result<()> {
    let def: Definition = serde_json::from_value(definition.clone()).map_err(|_| BAD)?;
    if steps.len() < 2
        || def.overview.chars().count() > 4000
        || def.steps.len() != steps.len()
        || def.elective_count > 29
    {
        return Err(BAD);
    }
    let mut electives = 0;
    for (index, (_, course)) in steps.iter().enumerate() {
        let item = def.steps.get(course.as_ref().ok_or(BAD)?).ok_or(BAD)?;
        if item.objectives.chars().count() > 1200
            || item.remediation.chars().count() > 1200
            || (!item.required && index == 0)
        {
            return Err(BAD);
        }
        if !item.required {
            electives += 1
        }
    }
    if def.elective_count > electives {
        return Err(BAD);
    }
    Ok(())
}
pub(super) async fn configure(db: &mut PgConnection, q: Curriculum) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    if q.p_expected_version < 1 {
        return Err(BAD);
    }
    let p = begin(db, &pid, "", "").await?.ok_or(DENIED)?;
    lock_scope(db, false).await?;
    let configured = !q.p_curriculum.is_null();
    if configured {
        validate(&q.p_curriculum, &steps(db).await?)?
    }
    let mut old = curriculum(db).await?;
    if let Some(obj) = old.as_object_mut() {
        obj.remove("revision");
    }
    if old == q.p_curriculum {
        return Ok(json!(p.try_get::<i32, _>("version")?));
    }
    let next = revision(db, &p, q.p_expected_version).await?;
    crate::invoice_repository::insert_dao::path_write_curricula(
        &mut *db,
        &pid,
        next,
        configured.then(|| q.p_curriculum.to_string()),
    )
    .await?;
    update_program(db, &pid, q.p_expected_version, next, Change::Curriculum).await?;
    audit(
        db,
        &pid,
        "learning.program.curriculum_changed",
        json!({"version":next,"configured":configured}),
    )
    .await?;
    Ok(json!(next))
}
pub(super) async fn exception(db: &mut PgConnection, q: Exception) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    let person = id(&q.p_participant_id)?;
    let reason = q.p_reason.trim_matches(' ');
    if !(2..=30).contains(&q.p_position)
        || q.p_expected_revision < 0
        || !(3..=500).contains(&reason.chars().count())
    {
        return Err(BAD);
    }
    let p = begin(db, &pid, "", &person).await?.ok_or(DENIED)?;
    if flag(&p, "archived")? {
        return Err(DENIED);
    }
    let course = dao::lock_course(db, q.p_position).await?.ok_or(DENIED)?;
    lock_scope(db, true).await?;
    crate::invoice_repository::row_dao::path_write_member()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current = dao::exception(db, q.p_position).await?;
    let next = q.p_expected_revision.checked_add(1).ok_or(STALE)?;
    let (version, active, previous) = current.unwrap_or_default();
    if version == next && active == q.p_active && previous == reason {
        return Ok(json!(version));
    }
    if version != q.p_expected_revision {
        return Err(STALE);
    }
    if active == q.p_active {
        return Err(BAD);
    }
    if q.p_active {
        let def = curriculum(db).await?;
        let reports = progress::read(db, &p, &def, std::slice::from_ref(&person)).await?;
        let steps = reports
            .get(&person)
            .and_then(|r| r["steps"].as_array())
            .ok_or(INVALID)?;
        if !steps
            .iter()
            .any(|s| s["course_id"] == course && s["state"] == "locked")
        {
            return Err(STALE);
        }
    }
    crate::invoice_repository::insert_dao::path_write_exceptions(
        &mut *db,
        &pid,
        &person,
        q.p_position,
        next,
        q.p_active,
        reason,
    )
    .await?;
    audit(
        db,
        &pid,
        "learning.program.prerequisite_exception",
        json!({"position":q.p_position,"revision":next,"active":q.p_active}),
    )
    .await?;
    Ok(json!(next))
}
