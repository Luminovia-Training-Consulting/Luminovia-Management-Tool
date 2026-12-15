use super::super::{period::stamp, records::instant};
use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_run_id: String,
    p_user_id: Option<String>,
}

fn lookup(list: &Value, key: &Value) -> Option<(usize, String)> {
    list.as_array()?
        .iter()
        .enumerate()
        .find(|(_, item)| item["id"] == *key)
        .map(|(i, item)| (i, item["title"].as_str().unwrap_or_default().into()))
}
#[derive(Default)]
struct CompletionFacts {
    pin: Option<i32>,
    level: Option<(i32, String)>,
    issued: bool,
    revoked: Option<jiff::Timestamp>,
    quiz: Option<i32>,
    passed: bool,
}
impl CompletionFacts {
    // Independent histories must never multiply one another's rows.
    async fn load(db: &mut PgConnection, competency: bool) -> Result<Self> {
        let mut facts = Self::default();
        let mut rows=sqlx::query("select 'quiz' kind,version::int rev,null::text data,passed from private.progress_quiz_attempts
            union all select 'certificate',null,revoked_at::text,null from private.progress_certificates
            union all select 'pin',revision::int,null,null from private.progress_framework where $1
            union all select 'level',revision::int,level_id::text,null from private.progress_levels where $1")
            .bind(competency).fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let r = row?;
            match text(&r, "kind")? {
                "quiz" => {
                    let version = r.try_get::<i32, _>("rev")?;
                    if facts
                        .quiz
                        .replace(version)
                        .is_some_and(|prior| prior != version)
                    {
                        return Err(INVALID);
                    }
                    facts.passed |= r.try_get::<Option<bool>, _>("passed")? == Some(true);
                }
                "pin" => facts.pin = facts.pin.max(Some(r.try_get("rev")?)),
                "level" => {
                    facts.level = facts
                        .level
                        .max(Some((r.try_get("rev")?, r.try_get("data")?)))
                }
                "certificate" => match r.try_get::<Option<&str>, _>("data")? {
                    Some(raw) => facts.revoked = facts.revoked.max(Some(stamp(raw)?)),
                    None => facts.issued = true,
                },
                _ => return Err(INVALID),
            }
        }
        Ok(facts)
    }
}

async fn requirements(
    db: &mut PgConnection,
    rules: &Value,
    facts: &PgRow,
    completion: &CompletionFacts,
) -> Result<Value> {
    if rules.is_null() {
        return Ok(Value::Null);
    }
    let version = i32::try_from(rules["version"].as_i64().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let rows = super::super::ordered_rows::first(
        db,
        sqlx::query(
            "select requirement,accepted,revision
 from private.progress_decisions where policy_version=$1 order by requirement,revision desc",
        )
        .bind(version),
    )
    .await?;
    let mut entries = BTreeMap::<String, Value>::new();
    for r in rows {
        entries.insert(text(&r,"requirement")?.into(),json!({"accepted":r.try_get::<bool,_>("accepted")?,"revision":r.try_get::<i32,_>("revision")?}));
    }
    let mut decision = |key: &str| {
        entries
            .remove(key)
            .unwrap_or_else(|| json!({"accepted":false,"revision":0}))
    };
    let mut assignment = Value::Null;
    if rules["assignment_id"].is_string() {
        let title: Option<&str> = facts.try_get("assignment_title")?;
        let state = review_state(db).await?;
        assignment = json!({"title":title.unwrap_or_default(),"met":state.as_deref()==Some("released"),"exception":decision("assignment")});
    }
    let mut competency = Value::Null;
    if let Some(n) = rules["competency_pin"].as_i64() {
        let pin = i32::try_from(n).map_err(|_| INVALID)?;
        let framework = match facts.try_get::<Option<&str>, _>("framework_body")? {
            Some(body) => policy::framework_record(pin, body)?,
            None => Value::Null,
        };
        let current = completion.pin;
        let chosen = completion.level.as_ref().map(|(_, level)| level.as_str());
        let title = lookup(&framework["competencies"], &rules["competency_id"])
            .map(|(_, name)| name)
            .unwrap_or_default();
        let minimum = lookup(&framework["levels"], &rules["minimum_level_id"]);
        let actual = chosen.and_then(|key| lookup(&framework["levels"], &json!(key)));
        let met = minimum
            .as_ref()
            .zip(actual.as_ref())
            .is_some_and(|(m, a)| a.0 >= m.0);
        competency = json!({"title":title,"minimum_level":minimum.map(|(_,name)|name).unwrap_or_default(),"met":met,
 "exception":decision("competency"),"review_available":current==Some(pin) && !framework.is_null()});
    }
    let verification = if rules["lecturer_verification"] == true {
        decision("verification")
    } else {
        Value::Null
    };
    Ok(
        json!({"version":version,"attendance_percent":rules["attendance_percent"],"assignment":assignment,
 "competency":competency,"verification":verification,"target_at":rules["target_at"]}),
    )
}

pub(super) async fn read(db: &mut PgConnection, input: Key) -> Result<Value> {
    let now = jiff::Timestamp::now();
    let user = input.p_user_id.as_deref().map(id).transpose()?;
    context(db, &id(&input.p_run_id)?, user.as_deref()).await?;
    // Each optional lookup yields at most one value. A missing review,
    // revoked certificate or obsolete pin must never discard the subject.
    let facts = sqlx::query(policy_fields!(
        "select s.status::text,
         (select title from private.progress_assignments where id=p.assignment_id) assignment_title,
         (select content::text from private.progress_framework where revision=p.competency_pin
          limit 1) framework_body,
         ",
        "from private.progress_subject s left join private.progress_policies p on p.version=s.policy_version"
    )).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let completed = text(&facts, "status")? == "completed";
    let rules = policy_record(&facts)?;
    let percent = rules["attendance_percent"].as_i64().unwrap_or(80);
    let completion = CompletionFacts::load(db, rules["competency_pin"].is_number()).await?;
    let policy = requirements(db, &rules, &facts, &completion).await?;
    let mut count = 0_usize;
    let mut ended = 0_usize;
    let mut verified = 0_usize;
    let mut ends = None;
    let mut update = None;
    let mut sessions = sqlx::query(
        "select s.starts_at::text,s.ends_at::text,a.state,a.minutes::bigint,a.updated_at::text
 from private.progress_sessions s left join private.progress_marks a on a.session_id=s.id",
    )
    .fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| sessions.as_mut().poll_next(cx)).await {
        let r = &row?;
        count += 1;
        let end = instant(text(r, "ends_at")?)?;
        let end_time = end.parse::<jiff::Timestamp>().map_err(|_| INVALID)?;
        if ends.as_ref().is_none_or(|(latest, _)| end_time > *latest) {
            ends = Some((end_time, end));
        }
        if let Some(at) = r.try_get::<Option<&str>, _>("updated_at")? {
            update = update.max(Some(stamp(at)?))
        }
        if end_time > now {
            continue;
        }
        ended += 1;
        if r.try_get::<Option<&str>, _>("state")? == Some("attended") {
            let minutes = r.try_get::<Option<i64>, _>("minutes")?.unwrap_or_default();
            let start = stamp(text(r, "starts_at")?)?;
            // Integer cross multiplication preserves the ceiling threshold for partial minutes.
            if i128::from(minutes) * 60_000_000 * 100
                >= (i128::from(end_time.as_microsecond()) - i128::from(start.as_microsecond()))
                    * i128::from(percent)
            {
                verified += 1;
            }
        }
    }
    drop(sessions);
    let ends = ends.map(|(_, wire)| wire);
    // Without a published quiz this requirement is met. A published quiz with no attempts
    // returns one null result. Any successful attempt satisfies the rule.
    let quiz = completion.quiz;
    let passed = quiz.is_none() || completion.passed;
    let issued = completion.issued;
    let reverify = completion
        .revoked
        .is_some_and(|at| update.is_none_or(|u| u <= at));
    let satisfied = |name: &str| {
        policy[name].is_null()
            || policy[name]["met"] == true
            || policy[name]["exception"]["accepted"] == true
    };
    let ready = completed
        && count != 0
        && ended == count
        && verified == count
        && passed
        && !reverify
        && satisfied("assignment")
        && satisfied("competency")
        && (policy["verification"].is_null() || policy["verification"]["accepted"] == true);
    let state = if issued {
        "issued"
    } else if ready {
        "ready"
    } else {
        "pending"
    };
    let mut out = json!({"enrolment_completed":completed,"session_count":count,"ended_count":ended,"verified_count":verified,
 "ends_at":ends,"quiz_version":quiz,"quiz_passed":passed,"reverify_required":reverify,"state":state,
 "rule_version":if policy.is_null(){1}else{2}});
    if !policy.is_null() {
        out["policy"] = policy
    }
    Ok(out)
}

pub(in crate::invoice_repository) const REVIEW_KEYS: &str =
    "select attempt_no,id::text,version from private.progress_review_facts";
pub(in crate::invoice_repository) const REVIEW_STATE: &str =
    "select state::text from private.progress_review_facts where id=$1::text::uuid and version=$2";
async fn review_state(db: &mut PgConnection) -> Result<Option<String>> {
    let mut latest = None;
    {
        let mut rows = sqlx::query_as::<_, (i32, String, Option<i32>)>(REVIEW_KEYS).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            latest = latest.max(Some(row?));
        }
    }
    let Some((_, id, Some(version))) = latest else {
        return Ok(None);
    };
    Ok(Some(
        sqlx::query_scalar(REVIEW_STATE)
            .bind(id)
            .bind(version)
            .fetch_one(db)
            .await?,
    ))
}
