//! Keep the company checklist deliberately separate from the internal snapshot.
use super::*;
fn check(
    code: &str,
    applies: bool,
    done: bool,
    blocking: bool,
    who: &str,
    href: Option<String>,
) -> Value {
    json!({"code":code,"applicable":applies,"complete":done,"blocking":blocking,"responsible":who,"href":href})
}
fn progress(view: &mut Value, checks: Vec<Value>, overdue: bool, finished: bool) {
    let mut total = 0;
    let mut done = 0;
    let mut blocked = false;
    for item in &checks {
        if item["applicable"] == true {
            total += 1;
            if item["complete"] == true {
                done += 1
            } else if item["blocking"] == true {
                blocked = true
            }
        }
    }
    view["status"] = json!(if done == total {
        if finished { "completed" } else { "ready" }
    } else if blocked || overdue {
        "blocked"
    } else {
        "attention_required"
    });
    view["percentage"] = json!((done * 100 + total / 2) / total.max(1));
    view["applicable_count"] = json!(total);
    view["completed_count"] = json!(done);
    view["checks"] = Value::Array(checks);
}
fn defaults(internal: bool) -> Value {
    json!({"version":0,"materials_required":internal,"customer_required":internal,"contact_required":true,"agreement_required":internal,"instructions_required":false,"instructions":"","instruction_version":1,"meeting_url":"","preparation_deadline":null,"sessions_confirmed":false})
}
async fn exam(batch: &mut Batch<'_>, key: &str) -> Result<ExamDecision> {
    let row = batch
        .one(
            "select written,required,timed,without_exam_version,version,run_id::text as batch_id
        from private.training_exam_settings where run_id=any($1::text[]::uuid[]) limit $2",
            key,
        )
        .await?
        .ok_or(INVALID)?;
    let rows = batch
        .rows(crate::invoice_repository::exam_papers::TRAINING, key)
        .await?;
    let paper = crate::invoice_repository::exam_papers::available(rows, key)?;
    ExamDecision::read(&row, paper)
}

#[derive(Default)]
struct Team {
    assigned: bool,
    own: bool,
    prepared: bool,
    access: bool,
    has_outline: bool,
    outlines_complete: bool,
    days: Vec<Value>,
    members: Vec<Value>,
    access_checks: Vec<Value>,
    outlines: Vec<Value>,
}
async fn team(
    batch: &mut Batch<'_>,
    key: &str,
    a: &Actor,
    delivery: &Value,
    open: bool,
    scope: Facts,
) -> Result<Team> {
    let days = schedule::days_with(batch, key, scope).await?;
    let assigned = !days.is_empty();
    let mut team = Team {
        assigned,
        own: days.contains_key(&a.key),
        prepared: assigned,
        access: assigned,
        outlines_complete: assigned,
        ..Team::default()
    };
    let mut receipts = HashMap::<(String, String), String>::new();
    for row in batch.rows(
        facts_query!(
            scope,
            "select lecturer_id::text,teaching_day::text,schedule_key,run_id::text as batch_id from ",
            "training_prepared where run_id=any($1::text[]::uuid[]) limit $2"
        ),
        key,
    )
    .await?
    {
        receipts.insert((row.try_get(0)?, row.try_get(1)?), row.try_get(2)?);
    }
    let people=batch.rows(facts_query!(scope, "select p.id::text,p.display_name,p.acknowledged,p.has_file,p.revision,p.file_id::text,p.file_name,c.access_key,p.run_id::text as batch_id from ", "start_people p left join ", "training_access_checks c on c.run_id=p.run_id and c.lecturer_id=p.id where p.run_id=any($1::text[]::uuid[]) order by p.display_name,p.id limit $2"),key).await?;
    if people.len() != days.len() {
        return Err(INVALID);
    }
    for person in people {
        let who: &str = person.try_get(0)?;
        let display: &str = person.try_get(1)?;
        let mine = who == a.key;
        let visible = mine || a.manager;
        let schedule = days.get(who).ok_or(INVALID)?;
        for (day, hash) in schedule {
            let confirmed = receipts.get(&(who.to_string(), day.clone())) == Some(hash);
            team.prepared &= confirmed;
            if visible {
                team.days.push(json!({"lecturer_id":who,"display_name":display,"day":day,"schedule_key":hash,"prepared":confirmed}));
            }
        }
        let expected = schedule::access_key(delivery, schedule);
        let prepared =
            expected.is_some() && person.try_get::<Option<&str>, _>(7)? == expected.as_deref();
        team.access &= prepared;
        let file: bool = person.try_get(3)?;
        team.has_outline |= file;
        team.outlines_complete &= file;
        if visible {
            team.access_checks.push(
                json!({"id":who,"display_name":display,"access_key":expected,"prepared":prepared}),
            );
            let document = if file {
                json!({"version_id":person.try_get::<&str,_>(5)?,"name":person.try_get::<&str,_>(6)?})
            } else {
                Value::Null
            };
            team.outlines.push(json!({"lecturer_id":who,"display_name":display,"revision":person.try_get::<Option<i32>,_>(4)?.unwrap_or_default(),"can_upload":mine&&open,"document":document}));
        }
        team.members.push(
            json!({"id":who,"display_name":display,"acknowledged":person.try_get::<bool,_>(2)?}),
        );
    }
    team.days
        .sort_by(|x, y| x["day"].as_str().cmp(&y["day"].as_str()));
    Ok(team)
}
pub(super) async fn snapshot(
    batch: &mut Batch<'_>,
    a: &Actor,
    course: &Value,
    summary: bool,
) -> Result<Value> {
    snapshot_with(batch, a, course, summary, None).await
}
pub(super) async fn snapshot_with(
    batch: &mut Batch<'_>,
    a: &Actor,
    course: &Value,
    summary: bool,
    alert: Option<(Value, ExamDecision)>,
) -> Result<Value> {
    let scope = if alert.is_some() {
        Facts::Alerts
    } else {
        Facts::Account
    };
    let key = course["id"].as_str().ok_or(INVALID)?;
    let start = time(&course["starts_at"])?;
    let finish = time(&course["ends_at"])?;
    let prior = start
        .map(|s| {
            Timestamp::from_microsecond(s.as_microsecond() - 86_400_000_000).map_err(|_| INVALID)
        })
        .transpose()?;
    let deadline = prior
        .into_iter()
        .chain(time(&course["preparation_deadline"])?)
        .min();
    let overdue = deadline.is_some_and(|d| d <= a.now);
    let finished = finish.is_some_and(|d| d <= a.now);
    let open = finish.is_some_and(|d| d > a.now);
    let delivery = schedule::delivery_with(batch, key, scope).await?;
    let delivered = delivery["ready"] == true;
    let contact = schedule::contact_ready(&schedule::contact_with(batch, key, scope).await?);
    let mut view = json!({"id":key,"title":course["title"],"organisation_name":course["organisation_name"],"time_zone":course["time_zone"],"delivery_type":course["delivery_type"],"venue":"","meeting_url":"","starts_at":course["starts_at"],"ends_at":course["ends_at"],"as_of":utc(a.now),"effective_deadline":deadline.map(utc),"can_manage":a.manager,"can_acknowledge":false,"tasks":[],"lecturers":[],"responsible_people":[],"documents":[],"jobs":[]});
    if course["company_only"] == true {
        view["company_preparation"] = json!(true);
        view["settings"] = defaults(false);
        let company = course["organisation_id"].as_str().ok_or(INVALID)?;
        progress(
            &mut view,
            vec![
                check(
                    "delivery",
                    true,
                    delivered,
                    false,
                    "company",
                    Some(format!("/courses/{key}/workspace#course-overview")),
                ),
                check(
                    "contact",
                    true,
                    contact,
                    false,
                    "company",
                    Some(format!("/client?company={company}#company-dispatch")),
                ),
            ],
            overdue,
            finished,
        );
        return Ok(view);
    }
    let (mut settings, decision) = if let Some(inputs) = alert {
        inputs
    } else {
        let settings = batch.one(
            "select version,materials_required,customer_required,contact_required,
            agreement_required,instructions_required,instructions,instruction_version,
            meeting_url,preparation_deadline::text,confirmed_schedule,confirmed_staffing,course_run_id::text as batch_id
            from private.start_settings where course_run_id=any($1::text[]::uuid[]) limit $2",
key).await?
        .as_ref()
        .map(|row| facts::settings(row, scope))
        .transpose()?
        .unwrap_or_else(|| defaults(true));
        (settings, exam(batch, key).await?)
    };
    let (staffed, confirmed) = schedule::staffing(batch, key, &settings, scope).await?;
    let team = team(batch, key, a, &delivery, open, scope).await?;
    let company = !course["organisation_id"].is_null();
    progress(
        &mut view,
        vec![
            check(
                "exam",
                true,
                decision.ready(),
                false,
                if team.assigned {
                    "lecturer"
                } else {
                    "management"
                },
                None,
            ),
            check(
                "teaching_outline",
                team.assigned && (open || team.has_outline),
                team.outlines_complete,
                false,
                "lecturer",
                None,
            ),
            check(
                "delivery",
                true,
                delivered,
                true,
                if company { "company" } else { "management" },
                a.manager
                    .then(|| format!("/courses?editRun={key}&focus=delivery")),
            ),
            check(
                "instructions",
                team.assigned,
                team.prepared,
                false,
                "lecturer",
                None,
            ),
            check(
                "sessions",
                true,
                confirmed,
                false,
                "management",
                (a.manager && !staffed).then(|| format!("/courses?run={key}&focus=staffing")),
            ),
            check(
                "contact",
                company,
                contact,
                false,
                "company",
                a.manager
                    .then(|| format!("/courses/{key}/workspace#course-overview")),
            ),
            check(
                "access",
                team.assigned,
                delivered && team.access,
                false,
                "lecturer",
                None,
            ),
        ],
        overdue,
        finished,
    );
    view["prepared_days"] = Value::Array(team.days);
    if summary {
        return Ok(view);
    }
    let platform = delivery["company_platform"] == true;
    let customer = course["customer"] == true;
    if customer && course["delivery_type"] == "onsite" {
        view["venue"] = delivery["venue"].clone()
    }
    if customer && !platform {
        let link = ["readiness_link", "meeting_link", "venue"]
            .iter()
            .filter_map(|field| delivery[*field].as_str())
            .find(|s| secure_url(s))
            .unwrap_or_default();
        view["meeting_url"] = json!(link);
    } else {
        settings["meeting_url"] = json!("")
    }
    for k in ["confirmed_schedule", "confirmed_staffing"] {
        settings.as_object_mut().ok_or(INVALID)?.remove(k);
    }
    settings["sessions_confirmed"] = json!(confirmed);
    view["settings"] = settings;
    view["staffed"] = json!(staffed);
    view["can_acknowledge"] = json!(a.lecturer && team.own);
    view["company_platform"] = json!(platform);
    view["exam_decision"] = decision.view(open && (a.manager || team.own));
    view["access_checks"] = Value::Array(team.access_checks);
    view["teaching_outlines"] = Value::Array(team.outlines);
    if a.manager {
        let mut people = team.members.clone();
        people.push(json!({"id":a.key,"display_name":a.name}));
        view["responsible_people"] = Value::Array(people);
    }
    view["lecturers"] = Value::Array(team.members);
    facts::details(batch, key, a, &mut view).await?;
    Ok(view)
}
