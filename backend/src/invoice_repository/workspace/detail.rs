use super::*;
use crate::invoice_repository::assessments::layout;
use std::collections::HashMap;
pub(super) async fn rows(db: &mut PgConnection, query: &'static str) -> Result<Vec<Value>> {
    sqlx::query_scalar::<_, String>(query)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(decode)
        .collect()
}
pub(super) async fn one(db: &mut PgConnection, query: &'static str) -> Result<Value> {
    Ok(sqlx::query_scalar::<_, String>(query)
        .fetch_optional(db)
        .await?
        .map(decode)
        .transpose()?
        .unwrap_or(Value::Null))
}
pub(super) fn time(v: &Value) -> Result<jiff::Timestamp> {
    v.as_str().ok_or(INVALID)?.parse().map_err(|_| INVALID)
}
fn number(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
pub(super) async fn load(db: &mut PgConnection, p: Detail) -> Result<Value> {
    let (run, mode) = match p {
        Detail::Browser {
            p_run_id,
            p_projection,
        } if matches!(p_projection.as_str(), "browser" | "browser_compact") => {
            (p_run_id, p_projection)
        }
        Detail::Full(p) => (p.p_run_id, "full".to_owned()),
        _ => return Err(BAD),
    };
    let c = context(db, &run).await?;
    let w = one(db, "select to_jsonb(d)::text from private.ws_details d").await?;
    let premium = flag(&c, "premium");
    let internal = flag(&c, "internal");
    let learner = flag(&c, "learner");
    let editor = flag(&c, "staff") || flag(&c, "client");
    let legacy = mode == "full";
    let mut a = fields(&c, "manager teacher learner client staff");
    a["lms_enabled"] = json!(premium);
    let mut out = fields(
        &c,
        "id title description syllabus time_zone delivery_type venue ended",
    );
    if !premium && c["delivery_type"] != "onsite" {
        out["venue"] = json!("")
    }
    out["access"] = a;
    out["lms_enabled"] = json!(premium);
    out["settings_version"] = json!(number(&w["settings_version"]));
    if !premium {
        out["learner_status"] = w["learner_status"].clone();
    }
    if !w["training_block_job_id"].is_null() {
        out["training_block_job_id"] = w["training_block_job_id"].clone();
    }
    contacts(db, &c, &w, &mut out).await?;
    let now = time(&w["snapshot"])?;
    let mut sessions = rows(
        db,
        "select to_jsonb(s)::text from private.ws_session_facts s order by starts_at,id",
    )
    .await?;
    for s in &mut sessions {
        if s["version"].is_null() {
            s["version"] = json!(0);
        }
        if !learner {
            s.as_object_mut()
                .ok_or(INVALID)?
                .remove("personal_register_status");
        }
        s["can_check_in"] = json!(
            premium
                && learner
                && s["attendance"].is_null()
                && facts::check_in_window(now, time(&s["starts_at"])?, time(&s["ends_at"])?)
        );
        s["can_verify"] = json!(premium && flag(&c, "staff") && time(&s["ends_at"])? <= now);
    }
    let mut files = rows(
        db,
        "select to_jsonb(f)::text from private.ws_files f order by hidden,created_at,id",
    )
    .await?;
    for f in &mut files {
        let obj = f.as_object_mut().ok_or(INVALID)?;
        obj.remove("created_at");
        if obj.remove("hidden") == Some(Value::Bool(true)) {
            f["can_download"] = json!(false);
        }
    }
    out["resources"] = Value::Array(files);
    out["share_options"] = if mode != "browser_compact" && flag(&c, "manager") {
        Value::Array(
            rows(
                db,
                "select to_jsonb(f)::text from private.ws_share f order by name,id",
            )
            .await?,
        )
    } else {
        json!([])
    };
    for k in ["questions", "preparation", "roster", "attendance_history"] {
        out[k] = json!([])
    }
    for k in [
        "quiz",
        "feedback",
        "feedback_summary",
        "repeat_request",
        "completion",
    ] {
        out[k] = Value::Null
    }
    out["notebook"] = json!({"body":"","version":0});
    out["exams"] = json!({"required":false,"version":null,"can_edit":false,"documents":[]});
    if premium {
        out["preparation"] = Value::Array(
            rows(
                db,
                "select to_jsonb(p)::text from private.ws_preparation p order by id",
            )
            .await?,
        );
        if legacy || !internal {
            out["questions"]=Value::Array(rows(db,"select (to_jsonb(q)-'created_at')::text from private.ws_questions q order by created_at").await?);
        }
        let note = one(db, "select to_jsonb(n)::text from private.ws_notebook n").await?;
        if !note.is_null() {
            out["notebook"] = note;
        }
        out["feedback"] = one(db, "select to_jsonb(f)::text from private.ws_feedback f").await?;
        if editor {
            out["feedback_summary"] = feedback_summary(db).await?;
            out["roster"] = roster(db, &sessions, legacy).await?;
        }
        if legacy && flag(&c, "staff") {
            out["attendance_history"] = Value::Array(
                rows(
                    db,
                    "select to_jsonb(a)::text from private.ws_audit a order by created_at desc",
                )
                .await?,
            );
        }
        out["completion"] =
            one(db, "select to_jsonb(x)::text from private.ws_completion x").await?;
        out["repeat_request"] =
            one(db, "select to_jsonb(x)::text from private.ws_repeat x").await?;
        out["quiz"] = quiz(db, &c).await?;
        if !flag(&c, "staff") && !flag(&c, "client") {
            use crate::invoice_repository::exams::window;
            window::bind(db, window::Source::Workspace).await?;
        }
        let docs = rows(
            db,
            "select to_jsonb(d)::text from private.ws_exam_files d order by created_at,id",
        )
        .await?
        .iter()
        .map(|d| {
            fields(
                d,
                if internal {
                    "id name version_id version audience"
                } else {
                    "id name version_id version audience can_remove"
                },
            )
        })
        .collect::<Vec<_>>();
        out["exams"] = json!({"required":flag(&c,"exam_required")&&(editor||flag(&w,"visible")),"version":editor.then(||number(&w["exam_version"])),"can_edit":editor&&flag(&c,"writable"),"documents":docs});
    }
    out["sessions"] = Value::Array(sessions);
    Ok(out)
}
async fn contacts(db: &mut PgConnection, c: &Value, w: &Value, out: &mut Value) -> Result<()> {
    let contacts = rows(
        db,
        "select to_jsonb(x)::text from private.ws_contact_facts x",
    )
    .await?;
    let selected = contacts.iter().find(|x| flag(x, "selected"));
    let premium = flag(c, "premium");
    let manager = flag(c, "manager");
    out["contact_options"] = if premium && manager {
        Value::Array(contacts.iter().map(|x| fields(x, "id name")).collect())
    } else {
        json!([])
    };
    if premium {
        out["selected_contact_id"] = json!(selected.filter(|_| manager).map(|p| &p["id"]));
    }
    let inherited = flag(w, "inherited");
    let internal = flag(c, "internal");
    let mut source = "course";
    let contact = if inherited {
        let mut candidates = contacts.iter().filter(|x| {
            flag(x, "active")
                && if flag(x, "configured") {
                    flag(x, "preferred")
                } else {
                    facts::reachable(x)
                }
        });
        selected.filter(|x| flag(x, "active")).or_else(|| {
            let item = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            source = if flag(item, "configured") {
                "company_default"
            } else {
                "company_single"
            };
            Some(item)
        })
    } else {
        selected.filter(|_| premium)
    };
    out["contact"] = json!(contact.map(|x| fields(x, "name email phone")));
    if internal && (inherited || contact.is_some()) {
        out["contact_source"] = json!(contact.map(|_| source));
    }
    out["meeting_link"] = Value::Null;
    if premium && c["delivery_type"] == "online" && !flag(c, "ended") && flag(c, "disclosed") {
        out["meeting_link"] = json!({"url":w["url"],"version":number(&w["link_version"]),"can_edit":(flag(c,"staff")||flag(c,"client"))&&flag(c,"writable")});
        if flag(w, "company_platform") {
            out["venue"] = json!("");
            out["meeting_link"]["company_platform"] = json!(true);
        }
    }
    Ok(())
}
async fn roster(db: &mut PgConnection, sessions: &[Value], legacy: bool) -> Result<Value> {
    let mut people = rows(db, "select to_jsonb(r)::text from private.ws_roster r").await?;
    let mut marks = HashMap::new();
    if legacy {
        for a in rows(db, "select to_jsonb(a)::text from private.ws_register a").await? {
            marks.insert((a["user_id"].clone(), a["session_id"].clone()), a);
        }
    }
    for p in &mut people {
        p["sessions"] = if legacy {
            Value::Array(sessions.iter().map(|s|{
let key=(p["user_id"].clone(),s["id"].clone());
let a=marks.get(&key).unwrap_or(&Value::Null);
json!({"session_id":s["id"],"state":a["state"],"minutes":a["minutes"],"version":number(&a["version"])})
}).collect())
        } else {
            json!([])
        };
    }
    Ok(Value::Array(people))
}
async fn feedback_summary(db: &mut PgConnection) -> Result<Value> {
    let mut facts = sqlx::query_as::<_, (Option<i64>, Option<String>)>(
        "select rating::bigint,comment from private.ws_feedback_facts",
    )
    .fetch(db);
    let mut count = 0_i64;
    let mut ratings = 0_i64;
    let mut sum = 0_i64;
    let mut comments = Vec::new();
    while let Some(fact) = std::future::poll_fn(|cx| facts.as_mut().poll_next(cx)).await {
        let (rating, comment) = fact?;
        count += 1;
        if let Some(rating) = rating {
            ratings += 1;
            sum += rating;
        }
        if let Some(comment) = comment.filter(|value| !value.is_empty()) {
            comments.push(comment);
        }
    }
    if count < 3 {
        return Ok(json!({"count":count,"average":null,"comments":[]}));
    }
    let average = (ratings > 0).then(|| ((sum * 100 + ratings / 2) / ratings) as f64 / 100.0);
    // SQL's filtered array aggregate returned null when no feedback had a comment.
    Ok(
        json!({"count":count,"average":average,"comments":(!comments.is_empty()).then_some(comments)}),
    )
}

pub(super) async fn quiz_state(db: &mut PgConnection) -> Result<Value> {
    // One snapshot for the current quiz and all of this actor's attempts.
    // Do not re-read or expose question bodies when validating a submission.
    let rows = sqlx::query_as::<_, (String, Option<i32>, Option<bool>)>(
        "select to_jsonb(q)::text,a.score::int,a.passed from private.ws_quiz_settings q
         left join private.ws_quiz_attempt_facts a on true order by a.created_at desc limit 11",
    )
    .fetch_all(db)
    .await?;
    let Some((settings, _, _)) = rows.first() else {
        return Ok(Value::Null);
    };
    if rows.len() > 10 {
        return Err(INVALID);
    }
    let mut settings = decode(settings.clone())?;
    let mut count = 0;
    let mut passed = false;
    let mut last_score = None;
    for (_, score, success) in rows {
        match (score, success) {
            (Some(value), Some(ok)) => {
                count += 1;
                passed |= ok;
                last_score.get_or_insert(value);
            }
            (None, None) => (),
            _ => return Err(INVALID),
        }
    }
    settings["attempts"] = json!(count);
    settings["passed"] = json!(passed);
    settings["last_score"] = json!(last_score);
    Ok(settings)
}

async fn quiz(db: &mut PgConnection, c: &Value) -> Result<Value> {
    let q = quiz_state(db).await?;
    if q.is_null() {
        return Ok(q);
    }
    let mut out = fields(
        &q,
        "version published pass_percent max_attempts attempts passed last_score",
    );
    let staff = flag(c, "staff");
    let participant = flag(c, "learner") && !staff;
    let pooled = !q["draw_count"].is_null();
    let (draft, request, positions) = if participant {
        sqlx::query_as::<_, (Option<String>, Option<String>, Option<Vec<i32>>)>(
            "select to_jsonb(d)::text,p.request_id::text,p.positions::int[]
             from (values (1)) seed(n) left join private.ws_draft d on true
             left join private.ws_draw p on $1",
        )
        .bind(pooled)
        .fetch_one(&mut *db)
        .await?
    } else {
        (None, None, None)
    };
    out["draft"] = draft.map(decode).transpose()?.unwrap_or(Value::Null);
    out["pool"] = if pooled {
        json!({"draw_count":q["draw_count"],"request_id":request})
    } else {
        Value::Null
    };

    // No prompt leaves its scoped view before a participant has a draw.
    // In particular, a client never receives a preview of the pooled bank.
    if pooled && !staff && request.is_none() {
        out["questions"] = json!([]);
        return Ok(out);
    }
    let prompts = rows(
        db,
        "select to_jsonb(x)::text from private.ws_prompt_facts x limit 21",
    )
    .await?;
    if prompts.len() > layout::MAX_QUESTIONS {
        return Err(INVALID);
    }
    let order = if pooled && !staff {
        let count = i32::try_from(number(&q["draw_count"])).map_err(|_| INVALID)?;
        layout::selection(
            positions.as_deref().ok_or(INVALID)?,
            count,
            layout::MAX_QUESTIONS,
        )?
    } else {
        (0..prompts.len()).collect()
    };
    if order.len() != prompts.len() {
        return Err(INVALID);
    }
    let mut by_position: [Option<Value>; layout::MAX_QUESTIONS] = std::array::from_fn(|_| None);
    for prompt in prompts {
        let index = usize::try_from(number(&prompt["position"]))
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or(INVALID)?;
        let slot = by_position.get_mut(index).ok_or(INVALID)?;
        if slot.is_some() {
            return Err(INVALID);
        }
        let mut item = fields(&prompt, "prompt options");
        if staff {
            item["correct"] = prompt["correct"].clone();
            if !prompt["question_id"].is_null() {
                item["source"] = fields(&prompt, "question_id revision");
            }
        }
        if !prompt["h5p_attribution"].is_null() {
            item["h5p_attribution"] = prompt["h5p_attribution"].clone();
        }
        *slot = Some(item);
    }
    out["questions"] = Value::Array(
        order
            .into_iter()
            .map(|i| by_position[i].take().ok_or(INVALID))
            .collect::<Result<Vec<_>>>()?,
    );
    Ok(out)
}
