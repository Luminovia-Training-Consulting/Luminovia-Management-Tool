use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_program_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_program_id: String,
    p_user_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_program_id: String,
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_offset: i32,
}

pub(super) async fn classes(db: &mut PgConnection, q: Key) -> Result<Value> {
    scope(db, &id(&q.p_program_id)?, "", "").await?;
    if !flag(&selected(db).await?, "manager")? {
        return Err(DENIED);
    }
    let def = curriculum(db).await?;
    let quota = def["elective_count"].as_u64().unwrap_or(0);
    let mut totals: HashMap<String, ClassTotals> = HashMap::new();
    let mut cursor: Option<String> = None;
    // Page participants, keeping every learner's modules in the same batch.
    // The repeatable-read snapshot also covers the final class ordering.
    loop {
        let page: Vec<(String, String)> = sqlx::query_as(
            "select user_id::text,class_id::text from private.paths_members m
        where active and class_id is not null and ($1::text is null or m.user_id>$1::text::uuid)
        order by m.user_id limit 500",
        )
        .bind(&cursor)
        .fetch_all(&mut *db)
        .await?;
        if page.is_empty() {
            break;
        }
        cursor = page.last().map(|(id, _)| id.clone());
        let users: Vec<_> = page.iter().map(|(id, _)| id.clone()).collect();
        let rows=sqlx::query("select m.user_id::text,s.curriculum_course_id::text,r.id::text receipt
        from private.paths_members m cross join private.paths_steps s
        left join private.paths_enrolments e on e.course_run_id=s.run and e.user_id=m.user_id and e.status in ('enrolled','completed')
        left join private.paths_receipts r on r.run_id=s.run and r.user_id=e.user_id and r.revoked_at is null
        where m.user_id=any($1::text[]::uuid[])").bind(&users).fetch_all(&mut *db).await?;
        let mut learners: HashMap<String, Credits> = HashMap::new();
        for row in rows {
            let learner = learners.entry(text(&row, "user_id")?).or_default();
            // The class report counts current receipts only, never legacy statuses.
            let done = u64::from(optional(&row, "receipt")?.is_some());
            if progress::required(&def, optional(&row, "curriculum_course_id")?) {
                learner.required += 1;
                learner.completed += done;
            } else {
                learner.electives += done
            }
        }
        let more = page.len() == 500;
        for (person, class) in page {
            let credits = learners.remove(&person).unwrap_or_default();
            let total = credits.required + quota;
            let done = credits.completed + quota.min(credits.electives);
            let group = totals.entry(class).or_default();
            group.learners += 1;
            group.finished += u64::from(total > 0 && total == done);
            group.slots += total;
            group.completed += done;
        }
        if !more {
            break;
        }
    }
    let mut output = Vec::new();
    for row in directory::sorted_classes(db).await? {
        let id: &str = row.try_get("id")?;
        if let Some(c) = totals.remove(id) {
            let name: &str = row.try_get("name")?;
            output.push(json!({"class_id":id,"class_name":name,"participants":c.learners,"participants_completed":c.finished,"module_slots":c.slots,"modules_completed":c.completed}));
        }
    }
    Ok(Value::Array(output))
}
#[derive(Default)]
struct Credits {
    required: u64,
    completed: u64,
    electives: u64,
}
#[derive(Default)]
struct ClassTotals {
    learners: u64,
    finished: u64,
    slots: u64,
    completed: u64,
}

pub(super) async fn report(db: &mut PgConnection, q: Target) -> Result<Value> {
    scope(db, &id(&q.p_program_id)?, "", "").await?;
    let a = actor(db).await?;
    let own = text(&a, "id")?;
    let learner = q
        .p_user_id
        .as_deref()
        .map(id)
        .transpose()?
        .unwrap_or_else(|| own.clone());
    if (learner != own && !flag(&a, "staff")?) || !flag(&selected(db).await?, "grades")? {
        return Err(DENIED);
    }
    if !sqlx::query_scalar::<_, bool>(
        "select exists(select from private.paths_members where active and user_id=$1::text::uuid)",
    )
    .bind(&learner)
    .fetch_one(&mut *db)
    .await?
    {
        return Err(DENIED);
    }
    grades(db, std::slice::from_ref(&learner))
        .await?
        .remove(&learner)
        .ok_or(INVALID)
}
pub(super) async fn cohort(db: &mut PgConnection, q: Page) -> Result<Value> {
    let term = search(&q.p_search)?;
    if q.p_offset < 0 {
        return Err(BAD);
    }
    scope(db, &id(&q.p_program_id)?, "", "").await?;
    if !flag(&actor(db).await?, "staff")? || !flag(&selected(db).await?, "grades")? {
        return Err(DENIED);
    }
    let mut page:Vec<(String,String)>=sqlx::query_as("select user_id::text,display_name from private.paths_members where active and strpos(lower(display_name),$1)>0 order by lower(display_name),user_id limit 31 offset $2")
 .bind(term).bind(q.p_offset).fetch_all(&mut *db).await?;
    let more = page.len() > 30;
    page.truncate(30);
    let users: Vec<_> = page.iter().map(|(u, _)| u.clone()).collect();
    let mut reports = grades(db, &users).await?;
    let mut rows = Vec::new();
    for (user, name) in page {
        rows.push(json!({"participant_id":user,"name":name,"report":reports.remove(&user).ok_or(INVALID)?}));
    }
    Ok(json!({"more":more,"rows":rows}))
}
async fn grades(db: &mut PgConnection, users: &[String]) -> Result<HashMap<String, Value>> {
    // Keep the access-filtered grade facts and choose the current release here.
    // The ordering puts the latest revision first for each learner/step pair.
    let mut rows=sqlx::query("select g.user_id::text,s.position::int,s.title,g.run_id::text,g.revision::int,g.released_at::text,g.policy_version::int,g.percent,g.passed
 from private.paths_grades g join private.paths_steps s on s.run=g.run_id where g.user_id=any($1::text[]::uuid[]) order by g.user_id,s.position,g.revision desc")
 .bind(users).fetch(db);
    #[derive(Default)]
    struct Grades {
        items: Vec<Value>,
        sum: u64,
        count: u64,
    }
    let mut grouped: HashMap<String, Grades> = HashMap::new();
    let mut previous = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let user = text(&row, "user_id")?;
        let position: i32 = row.try_get("position")?;
        if previous
            .as_ref()
            .is_some_and(|(id, pos)| id == &user && *pos == position)
        {
            continue;
        }
        previous = Some((user.clone(), position));
        let percent_text = optional(&row, "percent")?;
        let percent = percent_text.as_deref().map(parse).transpose()?;
        let passed = optional(&row, "passed")?.map(|s| parse(&s)).transpose()?;
        let grades = grouped.entry(user).or_default();
        if let Some(value) = percent_text {
            grades.sum += super::super::records::cents(&value)? as u64;
            grades.count += 1;
        }
        grades.items.push(json!({
 "position":position,"title":text(&row,"title")?,"course_id":text(&row,"run_id")?,
 "revision":row.try_get::<i32,_>("revision")?,"released_at":instant(&text(&row,"released_at")?)?,
 "policy_version":row.try_get::<i32,_>("policy_version")?,"percent":percent,"passed":passed
 }));
    }
    users
        .iter()
        .map(|user| {
            let grades = grouped.remove(user).unwrap_or_default();
            let mean = (grades.count > 0)
                .then(|| ((grades.sum + grades.count / 2) / grades.count) as f64 / 100.0);
            Ok((
                user.clone(),
                json!({"grade_count":grades.items.len(),"mean_percent":mean,"grades":grades.items}),
            ))
        })
        .collect()
}
