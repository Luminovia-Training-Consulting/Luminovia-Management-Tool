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
async fn requirements(db: &mut PgConnection, rules: &Value) -> Result<Value> {
    if rules.is_null() {
        return Ok(Value::Null);
    }
    let version = i32::try_from(rules["version"].as_i64().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let rows = sqlx::query(
        "select distinct on(requirement) requirement,accepted,revision
 from private.progress_decisions where policy_version=$1 order by requirement,revision desc",
    )
    .bind(version)
    .fetch_all(&mut *db)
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
    if let Some(key) = rules["assignment_id"].as_str() {
        let title: Option<String> = sqlx::query_scalar(
            "select title from private.progress_assignments where id=$1::text::uuid",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?;
        let state: Option<String> = sqlx::query_scalar(
            "select state::text from private.progress_reviews order by version desc limit 1",
        )
        .fetch_optional(&mut *db)
        .await?;
        assignment = json!({"title":title.unwrap_or_default(),"met":state.as_deref()==Some("released"),"exception":decision("assignment")});
    }
    let mut competency = Value::Null;
    if let Some(n) = rules["competency_pin"].as_i64() {
        let pin = i32::try_from(n).map_err(|_| INVALID)?;
        let framework = policy::framework(db, Some(pin)).await?;
        let current: Option<i32> = sqlx::query_scalar(
            "select revision from private.progress_framework order by revision desc limit 1",
        )
        .fetch_optional(&mut *db)
        .await?;
        let chosen: Option<String> = sqlx::query_scalar::<_, Option<String>>(
            "select level_id::text from private.progress_levels order by revision desc limit 1",
        )
        .fetch_optional(db)
        .await?
        .flatten();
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
    let user = input.p_user_id.as_deref().map(id).transpose()?;
    context(db, &id(&input.p_run_id)?, user.as_deref()).await?;
    let facts=sqlx::query("select s.status::text,row_to_json(p)::text as policy,now()::text as observed
 from private.progress_subject s left join private.progress_policies p on p.version=s.policy_version")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let completed = text(&facts, "status")? == "completed";
    let now = stamp(text(&facts, "observed")?)?;
    let rules = facts
        .try_get::<Option<&str>, _>("policy")?
        .map(parse)
        .transpose()?
        .unwrap_or(Value::Null);
    let percent = rules["attendance_percent"].as_i64().unwrap_or(80);
    let policy = requirements(db, &rules).await?;
    let sessions=sqlx::query("select s.starts_at::text,s.ends_at::text,a.state,a.minutes::bigint,a.updated_at::text
 from private.progress_sessions s left join private.progress_marks a on a.session_id=s.id order by s.ends_at")
 .fetch_all(&mut *db).await?;
    let mut ended = 0_usize;
    let mut verified = 0_usize;
    let mut ends = None;
    let mut update = None;
    for r in &sessions {
        let end = stamp(text(r, "ends_at")?)?;
        ends = Some(instant(text(r, "ends_at")?)?);
        if let Some(at) = r.try_get::<Option<&str>, _>("updated_at")? {
            update = update.max(Some(stamp(at)?))
        }
        if end > now {
            continue;
        }
        ended += 1;
        if r.try_get::<Option<&str>, _>("state")? == Some("attended") {
            let minutes = r.try_get::<Option<i64>, _>("minutes")?.unwrap_or_default();
            let start = stamp(text(r, "starts_at")?)?;
            // Integer cross multiplication preserves the ceiling threshold for partial minutes.
            if i128::from(minutes) * 60_000_000 * 100
                >= i128::from(end.as_microsecond() - start.as_microsecond()) * i128::from(percent)
            {
                verified += 1;
            }
        }
    }
    let (quiz, passed): (Option<i32>, bool) =
        sqlx::query_as("select version,passed from private.progress_quiz")
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or((None, true));
    let (issued, last_revoked): (bool, Option<String>) = sqlx::query_as(
        "select exists(select from private.progress_certificates where revoked_at is null),
         (select revoked_at::text from private.progress_certificates where revoked_at is not null
          order by revoked_at desc limit 1)",
    )
    .fetch_one(db)
    .await?;
    let reverify = last_revoked
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_some_and(|at| update.is_none_or(|u| u <= at));
    let satisfied = |name: &str| {
        policy[name].is_null()
            || policy[name]["met"] == true
            || policy[name]["exception"]["accepted"] == true
    };
    let ready = completed
        && !sessions.is_empty()
        && ended == sessions.len()
        && verified == sessions.len()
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
    let mut out = json!({"enrolment_completed":completed,"session_count":sessions.len(),"ended_count":ended,"verified_count":verified,
 "ends_at":ends,"quiz_version":quiz,"quiz_passed":passed,"reverify_required":reverify,"state":state,
 "rule_version":if policy.is_null(){1}else{2}});
    if !policy.is_null() {
        out["policy"] = policy
    }
    Ok(out)
}
