use super::*;
struct Fact {
    position: i32,
    course: Option<String>,
    title: String,
    required: bool,
    available: bool,
    enrolled: bool,
    removed: bool,
    receipt: Option<String>,
    completed: Option<String>,
    exception: Option<(i32, bool)>,
}
pub(super) fn required(def: &Value, key: Option<String>) -> bool {
    key.and_then(|key| def["steps"][key.as_str()]["required"].as_bool())
        .unwrap_or(true)
}
pub(super) async fn read(
    db: &mut PgConnection,
    program: &PgRow,
    def: &Value,
    users: &[String],
) -> Result<HashMap<String, Value>> {
    let mut people: HashMap<String, Vec<Fact>> =
        users.iter().map(|u| (u.clone(), Vec::new())).collect();
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let mut exceptions = HashMap::<(String, i32), (i32, bool)>::new();
    {
        let mut history=sqlx::query_as::<_,(String,i32,i32,bool)>("select user_id::text,position::int,revision::int,active from private.paths_exceptions where user_id=any($1::text[]::uuid[])").bind(users).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| history.as_mut().poll_next(cx)).await {
            let (user, position, revision, active) = row?;
            let current = exceptions
                .entry((user, position))
                .or_insert((revision, active));
            if revision > current.0 {
                *current = (revision, active);
            }
        }
    }
    let rows=sqlx::query("select m.user_id::text,s.position::int,s.course_id::text,s.title,s.curriculum_course_id::text,
 s.published,s.archived_at is not null archived,e.status::text,e.updated_at::text,r.id::text receipt,r.created_at::text,
 exists(select from private.paths_receipts h where h.run_id=s.run and h.user_id=m.user_id) history from private.paths_members m cross join private.paths_steps s
 left join private.paths_enrolments e on e.course_run_id=s.run and e.user_id=m.user_id
 left join private.paths_receipts r on r.run_id=s.run and r.user_id=m.user_id and r.revoked_at is null
 where m.user_id=any($1::text[]::uuid[]) order by s.position").bind(users).fetch_all(db).await?;
    for row in rows {
        let status = optional(&row, "status")?;
        let enrolled = matches!(status.as_deref(), Some("enrolled" | "completed"));
        let receipt = optional(&row, "receipt")?;
        // A revoked receipt rules out the legacy completed-enrolment fallback.
        let completed = if enrolled && receipt.is_some() {
            Some(text(&row, "created_at")?)
        } else if status.as_deref() == Some("completed") && !flag(&row, "history")? {
            Some(text(&row, "updated_at")?)
        } else {
            None
        };
        let user = text(&row, "user_id")?;
        let person = people.get_mut(&user);
        let exception = exceptions.remove(&(user, row.try_get("position")?));
        person.ok_or(INVALID)?.push(Fact {
            position: row.try_get("position")?,
            course: optional(&row, "course_id")?,
            title: text(&row, "title")?,
            required: required(def, optional(&row, "curriculum_course_id")?),
            available: row.try_get::<Option<bool>, _>("published")? == Some(true)
                && !flag(&row, "archived")?,
            enrolled,
            removed: status.as_deref() == Some("removed"),
            receipt,
            completed,
            exception,
        });
    }
    let rules = parse(&text(program, "path_rules")?)?;
    let sequential = flag(program, "sequential")?;
    let archived = flag(program, "archived")?;
    people
        .into_iter()
        .map(|(person, rows)| Ok((person, calculate(&rows, def, &rules, sequential, archived)?)))
        .collect()
}
fn calculate(
    rows: &[Fact],
    def: &Value,
    rules: &Value,
    sequential: bool,
    archived: bool,
) -> Result<Value> {
    let quota = def["elective_count"].as_u64().unwrap_or(0) as usize;
    let total = rows.iter().filter(|s| s.required).count() + quota;
    let mut electives = Vec::new();
    for s in rows.iter().filter(|s| !s.required) {
        if let Some(t) = &s.completed {
            electives.push((super::super::period::stamp(t)?, s.position))
        }
    }
    electives.sort();
    let credit: HashSet<_> = electives.into_iter().take(quota).map(|(_, i)| i).collect();
    let mut steps = Vec::with_capacity(rows.len());
    let mut completed = 0;
    let mut last = None;
    for (index, s) in rows.iter().enumerate() {
        let rule = &rules[s.position.to_string()];
        let mode = rule["mode"].as_str().unwrap_or("all");
        let mut met = mode != "any";
        let mut items = Vec::new();
        for prior in &rows[..index] {
            let needed = if rule.is_null() {
                sequential && prior.required
            } else {
                rule["positions"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&json!(prior.position)))
            };
            if !needed {
                continue;
            }
            let done = prior.completed.is_some();
            items.push(json!({"position":prior.position,"title":prior.title,"completed":done}));
            if mode == "any" {
                met |= done
            } else {
                met &= done
            }
        }
        met |= s.exception.is_some_and(|(_, active)| active);
        let done = s.completed.is_some();
        let credited = done && (s.required || credit.contains(&s.position));
        if credited {
            completed += 1;
            let time = s.completed.as_deref().ok_or(INVALID)?;
            let pair = (super::super::period::stamp(time)?, time);
            last = Some(last.map_or(pair, |old| std::cmp::max(old, pair)));
        }
        let state = if done {
            "completed"
        } else if !s.available || s.removed {
            "unavailable"
        } else if !met {
            "locked"
        } else if s.enrolled {
            "in_progress"
        } else if archived {
            "unavailable"
        } else {
            "ready"
        };
        let mut step = json!({"course_id":s.course,"title":s.title,"state":state,
 "receipt_id":s.receipt.as_ref().filter(|_|done),
 "prerequisite_exception":s.exception.map(|(revision,active)|json!({"revision":revision,"active":active})),
 "can_open":s.available&&s.enrolled&&(done||met)});
        if !def.is_null() {
            step["completion_credited"] = json!(credited)
        }
        if state == "locked" {
            step["prerequisites"] = json!({"mode":mode,"items":items})
        }
        steps.push(step);
    }
    let at = last
        .filter(|_| completed == total)
        .map(|(_, value)| instant(value))
        .transpose()?;
    Ok(json!({"completed":completed,"total":total,"completed_at":at,"steps":steps}))
}
