use super::*;

// The overloaded API distinguishes an omitted argument from explicit null.
fn supplied<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_run_id: String,
    #[serde(default, deserialize_with = "supplied")]
    p_projection: Option<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Results {
    p_user_id: Option<String>,
    p_organisation_id: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    p_run_id: Option<Value>,
}

pub(super) async fn results(db: &mut PgConnection, input: Results) -> Result<Value> {
    let user = input.p_user_id.as_deref().map(id).transpose()?;
    let org = input.p_organisation_id.as_deref().map(id).transpose()?;
    let run = input
        .p_run_id
        .map(|v| id(v.as_str().ok_or(BAD)?))
        .transpose()?;
    sqlx::query(
        "select set_config('luminovia.timed_user',coalesce($1::text,auth.uid()::text),true)",
    )
    .bind(user)
    .execute(&mut *db)
    .await?;
    let rows:Vec<String>=sqlx::query_scalar("select row_to_json(item)::text from
 (select run_id,course,title,score,pass_percent,published_at from private.timed_results
 where ($1::text is null or organisation_id=$1::text::uuid) and ($2::text is null or run_id=$2::text::uuid)) item
 order by item.published_at desc,item.run_id").bind(org).bind(run).fetch_all(db).await?;
    let mut list = vec![];
    let mut sum = 0_i64;
    for source in rows {
        let mut item = parse(&source)?;
        let score = item["score"].as_i64().ok_or(INVALID)?;
        let threshold = item
            .as_object_mut()
            .ok_or(INVALID)?
            .remove("pass_percent")
            .and_then(|v| v.as_i64())
            .ok_or(INVALID)?;
        item["passed"] = json!(score >= threshold);
        sum += score;
        list.push(item);
    }
    let count = list.len() as i64;
    let average = if count == 0 {
        Value::Null
    } else {
        let hundredths = (sum * 100 + count / 2) / count;
        parse(&format!("{}.{:02}", hundredths / 100, hundredths % 100))?
    };
    Ok(json!({"average":average,"results":list}))
}

pub(super) async fn read(db: &mut PgConnection, input: Request) -> Result<Value> {
    let nav = match input.p_projection {
        None => false,
        Some(v) if v == "navigation" => true,
        _ => return Err(BAD),
    };
    context(db, &id(&input.p_run_id)?).await?;
    require(db, "select id from private.timed_scope").await?;
    let Some(row)=sqlx::query("select title,visible_from::text,starts_at::text,ends_at::text,pass_percent::integer,version,
 required,published,manager,teacher,client,learner,own_extra,writable,submitted_at::text,enrolled,
 statement_timestamp()::text as observed from private.timed_schedule_facts")
 .fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
    let now = stamp(text(&row, "observed")?)?;
    let start = stamp(text(&row, "starts_at")?)?;
    let end = stamp(text(&row, "ends_at")?)?;
    let visible = stamp(text(&row, "visible_from")?)?;
    let manager = flag(&row, "manager")?;
    let grader = manager || flag(&row, "teacher")?;
    let client = flag(&row, "client")?;
    let learner = flag(&row, "learner")?;
    let writable = flag(&row, "writable")?;
    let required = flag(&row, "required")?;
    let published = flag(&row, "published")?;
    let submitted = row
        .try_get::<Option<&str>, _>("submitted_at")?
        .map(instant)
        .transpose()?;
    let own_end = extend(end, row.try_get("own_extra")?)?;
    let effective = if learner { own_end } else { end };
    if !grader
        && !client
        && (!learner
            || !required
            || now < visible
            || (now >= effective && submitted.is_none() && !published))
    {
        return Ok(Value::Null);
    }
    let open = required && !published && now >= start && now < own_end;
    let can_grade = grader && writable;
    if nav {
        let has_rows = required
            && (grader || client)
            && sqlx::query("select participant_id from private.timed_roster limit 1")
                .fetch_optional(db)
                .await?
                .is_some();
        return Ok(
            json!({"required":required,"published":published,"open":open,"can_grade":can_grade,"has_rows":has_rows}),
        );
    }
    let mut rows = vec![];
    if required && (grader || client) {
        let roster:Vec<String>=sqlx::query_scalar("select row_to_json(r)::text from private.timed_roster r order by r.name,r.participant_id")
 .fetch_all(&mut *db).await?;
        for source in roster {
            let person = parse(&source)?;
            let allowance = if manager && person["enrolled"] == true {
                json!({"extra_minutes":person["extra_minutes"],"revision":person["revision"]})
            } else {
                Value::Null
            };
            rows.push(json!({"participant_id":person["participant_id"],"name":person["name"],"submitted_at":person["submitted_at"],
 "score":person["score"],"version_id":person["version_id"],"file_name":person["file_name"],
 "grade_import_eligible":person["eligible"],"time_allowance":allowance}));
        }
    }
    let paper = if learner && open {
        Some(
            sqlx::query("select id from private.timed_student_paper limit 1")
                .fetch_optional(&mut *db)
                .await?
                .is_some(),
        )
    } else {
        None
    };
    let mut draft = Value::Null;
    if paper == Some(true) && submitted.is_none() {
        let item:Option<(String,String)>=sqlx::query_as("select version_id::text,name from private.timed_draft d order by d.created_at desc,d.version_id desc limit 1")
 .fetch_optional(&mut *db).await?;
        if let Some((key, name)) = item {
            draft = json!({"version_id":key,"name":name})
        }
    }
    let deadline = if grader {
        extend(end, latest_allowance(db).await?)?
    } else {
        effective
    };
    let submit = paper == Some(true) && submitted.is_none() && writable && flag(&row, "enrolled")?;
    Ok(
        json!({"title":text(&row,"title")?,"visible_from":utc(visible),"starts_at":utc(start),"ends_at":utc(end),
 "pass_percent":row.try_get::<i32,_>("pass_percent")?,"version":row.try_get::<i32,_>("version")?,
 "required":required,"published":published,"open":open,"grading_open":now>=deadline,
 "learner_ends_at":learner.then(||utc(effective)),"can_set_extra_time":manager && required && now<start && writable,
 "student_paper_available":paper,"can_submit":submit,"can_grade":can_grade,"submitted_at":submitted,"draft":draft,"rows":rows}),
    )
}
