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
    let scope = match user {
        Some(user) => sqlx::query("select set_config('luminovia.timed_user',$1,true)").bind(user),
        None => sqlx::query("select set_config('luminovia.timed_user',auth.uid()::text,true)"),
    };
    scope.execute(&mut *db).await?;
    let rows=sqlx::query("select run_id::text,course,title,score,pass_percent,published_at::text from private.timed_results r
 where ($1::text is null or organisation_id=$1::text::uuid) and ($2::text is null or r.run_id=$2::text::uuid)
 order by r.published_at desc,r.run_id").bind(org).bind(run).fetch_all(db).await?;
    let mut list = Vec::with_capacity(rows.len());
    let mut sum = 0_i64;
    for r in rows {
        let score = r.try_get::<i32, _>("score")?;
        let threshold = r.try_get::<i32, _>("pass_percent")?;
        sum += i64::from(score);
        list.push(json!({"run_id":text(&r,"run_id")?,"course":text(&r,"course")?,"title":text(&r,"title")?,
 "score":score,"published_at":instant(text(&r,"published_at")?)?,"passed":score>=threshold}));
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
 required,published,manager,teacher,client,learner,writable,submitted_at::text,enrolled from private.timed_schedule_base")
 .fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
    let now = jiff::Timestamp::now();
    let start = stamp(text(&row, "starts_at")?)?;
    let end = stamp(text(&row, "ends_at")?)?;
    let visible = stamp(text(&row, "visible_from")?)?;
    let manager = flag(&row, "manager")?;
    let grader = manager || flag(&row, "teacher")?;
    let client = flag(&row, "client")?;
    let learner = flag(&row, "learner")?;
    let writable = flag(&row, "writable")?;
    let required = exam_setting(&row, "required")?;
    let published = flag(&row, "published")?;
    let submitted = row
        .try_get::<Option<&str>, _>("submitted_at")?
        .map(instant)
        .transpose()?;
    let own_end = extend(end, current_allowance(db, OWN).await?.1)?;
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
            && sqlx::query("select participant_id from private.timed_roster_base limit 1")
                .fetch_optional(db)
                .await?
                .is_some();
        return Ok(
            json!({"required":required,"published":published,"open":open,"can_grade":can_grade,"has_rows":has_rows}),
        );
    }
    let times = if grader {
        allowances(db).await?
    } else {
        Allowances::default()
    };
    let mut rows = vec![];
    if required && (grader || client) {
        let roster=sqlx::query("select participant_id::text,name,enrolled,submitted_at::text,score,version_id::text,file_name,eligible
 from private.timed_roster_base r order by r.name,r.participant_id").fetch_all(&mut *db).await?;
        for p in roster {
            let allowance = if manager && p.try_get::<bool, _>("enrolled")? {
                let (revision, minutes) = times
                    .visible
                    .get(text(&p, "participant_id")?)
                    .copied()
                    .unwrap_or_default();
                json!({"extra_minutes":minutes,"revision":revision})
            } else {
                Value::Null
            };
            rows.push(json!({"participant_id":text(&p,"participant_id")?,"name":text(&p,"name")?,
 "submitted_at":p.try_get::<Option<&str>,_>("submitted_at")?.map(instant).transpose()?,
 "score":p.try_get::<Option<i32>,_>("score")?,"version_id":p.try_get::<Option<&str>,_>("version_id")?,
 "file_name":p.try_get::<Option<&str>,_>("file_name")?,"grade_import_eligible":p.try_get::<Option<bool>,_>("eligible")?,
 "time_allowance":allowance}));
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
        let current = super::super::ordered_rows::newest_id(
            db,
            sqlx::query("select version_id::text,created_at::text from private.timed_draft"),
        )
        .await?;
        if let Some(key) = current {
            let name: String = sqlx::query_scalar(
                "select name from private.timed_draft where version_id=$1::text::uuid",
            )
            .bind(&key)
            .fetch_one(&mut *db)
            .await?;
            draft = json!({"version_id":key,"name":name});
        }
    }
    let deadline = if grader {
        extend(end, times.maximum)?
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
