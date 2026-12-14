use super::*;
use jiff::Timestamp;
mod identity;
pub(super) async fn monitor(db: &mut PgConnection, p: Run) -> Result<Value> {
    scope(db, Some(&p.p_run_id), None, "").await?;
    let Some(row)=sqlx::query("select through::text,reported_at::text,submitted,retries,failure from private.placement_delivery").fetch_optional(db).await? else{return Ok(Value::Null)};
    let time = |key: &str| -> Result<Option<String>> {
        row.try_get::<Option<&str>, _>(key)?
            .map(instant)
            .transpose()
    };
    Ok(
        json!({"through":time("through")?,"reported_at":time("reported_at")?,
    "submitted":row.try_get::<Option<i32>,_>("submitted")?,"retries":row.try_get::<Option<i32>,_>("retries")?,
    "failure":row.try_get::<Option<&str>,_>("failure")?}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Window {
    p_run_id: String,
    p_from: String,
    p_until: String,
}
pub(super) async fn statements(db: &mut PgConnection, p: Window) -> Result<Value> {
    scope(db, Some(&p.p_run_id), None, "").await?;
    let start = p.p_from.parse::<Timestamp>().map_err(|_| BAD)?;
    let end = p.p_until.parse::<Timestamp>().map_err(|_| BAD)?;
    if !(1..=366 * 86_400_000_000i64).contains(&(end.as_microsecond() - start.as_microsecond())) {
        return Err(BAD);
    }
    sqlx::query("select set_config('luminovia.xapi_start',$1,true),set_config('luminovia.xapi_end',$2,true)").bind(start.to_string()).bind(end.to_string()).execute(&mut *db).await?;
    let facts=sqlx::query("select happened::text,kind,version::text,data::text,source_id::text,user_id::text,organisation_id::text,part,score,passed,option_count,correct::text,maximums::text,threshold from private.placement_statement_facts limit 2001").fetch_all(db).await?;
    if facts.len() > 2000 {
        return Err(ReadError::TooLarge);
    }
    let key = identity::Key::load().await?;
    let course = key.pseudonym(&format!("course:{}", id(&p.p_run_id)?))?;
    // Match the original ordering without constructing composite IDs in SQL.
    let mut events = Vec::with_capacity(facts.len());
    for fact in &facts {
        let at = crate::invoice_repository::period::stamp(text(fact, "happened")?)?;
        let kind = text(fact, "kind")?;
        let source = text(fact, "source_id")?;
        let user = text(fact, "user_id")?;
        let suffix = match kind {
            "attempt" | "completion" | "revocation" => String::new(),
            "h5p-answer" => format!(":{}", text(fact, "part")?),
            "h5p-playback" => format!(":{user}"),
            "weighted-grade" | "scorm-playback" => format!(":{user}:{}", text(fact, "part")?),
            "text-exam" => format!(":{user}:{}:{}", text(fact, "version")?, text(fact, "part")?),
            _ => return Err(INVALID),
        };
        events.push(((at, kind, source, suffix), fact));
    }
    events.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let statements = events
        .into_iter()
        .map(|((_, _, _, suffix), fact)| statement(fact, &key, &course, &suffix))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"profile":"luminovia-lms-1","xapi_version":"1.0.3","statements":statements}))
}
fn uuid(mut hash: [u8; 20]) -> Result<String> {
    hash[6] = (hash[6] & 15) | 80;
    hash[8] = (hash[8] & 63) | 128;
    let n = u128::from_be_bytes(hash[..16].try_into().map_err(|_| INVALID)?);
    let h = format!("{n:032x}");
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
        .ok_or(INVALID)
}
fn total(v: &Value) -> Result<f64> {
    v.as_array().ok_or(INVALID)?.iter().map(number).sum()
}
fn statement(row: &PgRow, key: &identity::Key, course: &str, suffix: &str) -> Result<Value> {
    let kind = text(row, "kind")?;
    let verb = match kind {
        "revocation" => "voided",
        "attempt" => "attempted",
        "completion" | "h5p-playback" | "scorm-playback" => "completed",
        "h5p-answer" => "answered",
        "weighted-grade" | "text-exam" => "scored",
        _ => return Err(INVALID),
    };
    let source = text(row, "source_id")?;
    let subject = if kind == "revocation" {
        "certificate-service"
    } else {
        text(row, "user_id")?
    };
    let actor = key.pseudonym(&format!("{}:{subject}", text(row, "organisation_id")?))?;
    let mut result = json!({"id":key.statement_id(kind,suffix,source)?,"timestamp":instant(text(row,"happened")?)?,
 "actor":{"objectType":"Agent","account":{"homePage":"https://luminovia.org","name":actor}},
 "verb":{"id":format!("http://adlnet.gov/expapi/verbs/{verb}")}});
    if kind == "revocation" {
        result["object"] =
            json!({"objectType":"StatementRef","id":key.statement_id("completion","",source)?});
        return Ok(result);
    }
    let course = format!("https://luminovia.org/xapi/activities/course/{course}");
    let activity = match kind {
        "attempt" | "h5p-answer" => format!("{course}/quiz/{}", text(row, "version")?),
        "text-exam" => format!("{course}/text-exam/{}", text(row, "version")?),
        "weighted-grade" => format!("{course}/weighted-grade"),
        "h5p-playback" => format!("{course}/h5p/{}", key.pseudonym(&format!("h5p:{source}"))?),
        "scorm-playback" => format!(
            "{course}/scorm/{}",
            key.pseudonym(&format!("scorm:{source}:{}", text(row, "part")?))?
        ),
        _ => course,
    };
    result["object"] = json!({"objectType":"Activity","id":activity});

    result["result"] = match kind {
        "attempt" | "weighted-grade" | "text-exam" => {
            let (score, passed, raw) = match kind {
                "text-exam" => {
                    let actual = total(&parse(text(row, "data")?)?)?;
                    let maximum = total(&parse(text(row, "maximums")?)?)?;
                    if maximum <= 0.0 || !actual.is_finite() || !maximum.is_finite() {
                        return Err(INVALID);
                    }
                    let score = actual * 100.0 / maximum;
                    let threshold = f64::from(row.try_get::<i32, _>("threshold")?);
                    (score, actual * 100.0 >= maximum * threshold, json!(score))
                }
                "attempt" => {
                    let value = text(row, "score")?.parse::<i32>().map_err(|_| INVALID)?;
                    (
                        f64::from(value),
                        text(row, "passed")?.parse::<bool>().map_err(|_| INVALID)?,
                        json!(value),
                    )
                }
                _ => {
                    let score = text(row, "score")?.parse::<f64>().map_err(|_| INVALID)?;
                    (
                        score,
                        text(row, "passed")?.parse::<bool>().map_err(|_| INVALID)?,
                        json!(score),
                    )
                }
            };
            if !score.is_finite() {
                return Err(INVALID);
            }
            json!({"score":{"scaled":score/100.0,"raw":raw,"min":0,"max":100},"success":passed})
        }
        "h5p-answer" => {
            let position = text(row, "part")?
                .parse::<u64>()
                .map_err(|_| INVALID)?
                .checked_add(1)
                .ok_or(INVALID)?;
            let answer = parse(text(row, "data")?)?;
            let response = answer
                .as_u64()
                .ok_or(INVALID)?
                .checked_add(1)
                .ok_or(INVALID)?;
            let count =
                u64::try_from(row.try_get::<i32, _>("option_count")?).map_err(|_| INVALID)?;
            if !(2..=6).contains(&count) || response > count {
                return Err(INVALID);
            }
            let correct = parse(text(row, "correct")?)?;
            let choices = (1..=count)
                .map(|i| json!({"id":format!("choice-{i}")}))
                .collect::<Vec<_>>();
            result["context"] =
                json!({"contextActivities":{"parent":[{"objectType":"Activity","id":activity}]}});
            result["object"] = json!({"objectType":"Activity","id":format!("{activity}/h5p/{position}"),
 "definition":{"type":"http://adlnet.gov/expapi/activities/cmi.interaction","interactionType":"choice","choices":choices}});
            json!({"completion":true,"response":format!("choice-{response}"),"success":answer==correct})
        }
        _ => json!({"completion":true}),
    };
    Ok(result)
}
