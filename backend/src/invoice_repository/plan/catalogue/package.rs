mod delivery;
mod materials;
use super::*;
use crate::invoice_repository::canonical::CourseDigest;
fn check(p: &Value, linked: bool) -> Result<Value> {
    keys(
        p,
        "format version organisation_name course run offer materials",
    )?;
    let c = &p["course"];
    let mut r = p["run"].clone();
    keys(
        c,
        "title description syllabus prerequisites exam_required topics planning_budget",
    )?;
    if !r.is_null() {
        keys(
            &r,
            "time_zone delivery_type venue teaching_language exam_required sessions delivery",
        )?;
    }
    let name = |s: &Value| {
        s.as_str()
            .is_some_and(|s| (1..=200).contains(&s.trim_matches(' ').chars().count()))
    };
    if p["format"] != "luminovia.course"
        || p["version"].as_f64() != Some(1.0)
        || !name(&c["title"])
        || (!p["organisation_name"].is_null() && !name(&p["organisation_name"]))
        || p.get("materials")
            .is_some_and(|v| v.as_array().is_none_or(|a| a.len() > 10))
        || [
            ("description", 12000),
            ("syllabus", 30000),
            ("prerequisites", 8000),
        ]
        .iter()
        .any(|(k, n)| {
            c.get(*k)
                .is_some_and(|v| v.as_str().is_none_or(|s| s.chars().count() > *n))
        })
        || [c, &r].iter().any(|v| {
            v.get("exam_required")
                .is_some_and(|x| !x.is_boolean() || !linked && x == true)
        })
    {
        return Err(BAD);
    }
    if r.is_null() {
        return if p["offer"].is_null() {
            Ok(r)
        } else {
            Err(BAD)
        };
    }
    if !r["time_zone"].is_string()
        || !matches!(r["delivery_type"].as_str(), Some("online" | "onsite"))
        || !r["teaching_language"].is_null()
            && !matches!(r["teaching_language"].as_str(), Some("de" | "en"))
        || r.get("venue").is_some_and(|x| {
            x.as_str().is_none_or(|s| {
                !s.trim().is_empty() && !exchange::portable::location(s) || s.chars().count() > 500
            })
        })
        || !r["delivery"].is_null() && (!linked || !r["delivery"].is_object())
        || !linked
            && (!r["teaching_language"].is_null()
                || !c["planning_budget"].is_null()
                || ["syllabus", "prerequisites"].iter().any(|k| {
                    c[*k]
                        .as_str()
                        .is_some_and(|s| !s.trim_matches(' ').is_empty())
                }))
    {
        return Err(BAD);
    }
    r.as_object_mut().ok_or(BAD)?.remove("delivery");
    let slots = r["sessions"].as_array_mut().ok_or(BAD)?;
    if !(1..=60).contains(&slots.len()) {
        return Err(BAD);
    }
    for slot in slots {
        keys(slot, "starts_at ends_at")?;
        for k in ["starts_at", "ends_at"] {
            slot[k] = json!(import_orders::package::instant(
                &slot[k],
                !linked && p["offer"]["pricing"].get("total_amount").is_none()
            )?);
        }
    }
    exchange::schedule(&r["sessions"], true)?;
    Ok(r)
}
pub(super) async fn import(
    db: &mut PgConnection,
    dest: &str,
    key: &str,
    publish: bool,
    p: &Value,
    actor: &PgRow,
) -> Result<String> {
    if !actor.try_get::<bool, _>("courses")? || !actor.try_get::<bool, _>("management")? {
        return Err(DENIED);
    }
    let offer = &p["offer"];
    if !offer.is_object() {
        return Err(BAD);
    }
    if offer.get("internal_customer_price").is_some() {
        let response = exchange::intake::plan_price(
            db,
            json!({"p_request_id":key,"p_organisation_id":dest,"p_payload":p,"p_publish":publish}),
        )
        .await?;
        return uuid(&response["job_id"]);
    }
    let receipt = exchange_item(db, Some(dest), key, publish, p, None)
        .await
        .map_err(|error| match error {
            exchange::intake::Failure::Storage(e) => e,
            exchange::intake::Failure::Denied(_) => DENIED,
            exchange::intake::Failure::Conflict(_) | exchange::intake::Failure::Gone => STALE,
            _ => BAD,
        })?;
    uuid(&receipt["job_id"])
}

use exchange::intake::Failure;
type ExchangeResult<T> = std::result::Result<T, Failure>;

async fn replay(db: &mut PgConnection, digest: &CourseDigest) -> ExchangeResult<Option<Value>> {
    let Some(row) = crate::invoice_repository::projection_dao::plan_cat_previous()
        .row_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let stored: &[u8] = row.try_get("request_digest")?;
    if !digest.matches(stored) {
        return Err(Failure::Conflict(
            "Course exchange request changed or is no longer available",
        ));
    }
    let template: Option<&str> = row.try_get("template_id")?;
    let run: Option<&str> = row.try_get("course_run_id")?;
    let job: Option<&str> = row.try_get("job_id")?;
    let run_exists = row.try_get::<bool, _>("run_present")?;
    let job_exists = row.try_get::<bool, _>("job_present")?;
    if template.is_some() && !row.try_get::<bool, _>("template_present")?
        || run.is_some() && !run_exists
        || job.is_some() && !job_exists
    {
        return Err(if !run_exists && !job_exists {
            Failure::Gone
        } else {
            Failure::Conflict("course_json_targets_partial")
        });
    }
    if template.is_none() && job.is_none() {
        return Err(Failure::Gone);
    }
    Ok(Some(
        json!({"template_id":template,"course_run_id":run,"job_id":job,"published":row.try_get::<bool,_>("published")?}),
    ))
}

/// Plan operations and the two direct import methods share one transaction,
/// one receipt namespace and identical authorisation at the point of writing.
pub(in crate::invoice_repository) async fn exchange_item(
    db: &mut PgConnection,
    dest: Option<&str>,
    key: &str,
    publish: bool,
    p: &Value,
    copy: Option<bool>,
) -> ExchangeResult<Value> {
    let offer = &p["offer"];
    let linked = if offer.is_null() {
        if publish {
            return Err(BAD.into());
        }
        true
    } else {
        if dest.is_none() || offer.get("internal_customer_price").is_some() {
            return Err(BAD.into());
        }
        offer["linked_course"].as_bool().ok_or(BAD)?
    };
    let mut run = check(p, linked)?;
    let digest = CourseDigest::management(dest, publish, p, false)?;
    crate::invoice_repository::row_dao::plan_cat_account()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::plan_cat_roles()
        .drain(&mut *db)
        .await?;
    dao::importer(db, !offer.is_null())
        .await?
        .ok_or(Failure::Denied("course_json_access"))?;
    let review = if copy.is_some() {
        Some(exchange::lock_candidates(db, dest, p).await?)
    } else {
        None
    };
    if !crate::invoice_repository::context_dao::plan(db, key, dest.unwrap_or_default()).await? {
        return Err(DENIED.into());
    }
    if let Some(receipt) = replay(db, &digest).await? {
        return Ok(receipt);
    }
    if linked && publish && delivery::requires_meeting(&p["run"]) {
        return Err(Failure::Invalid("course_json_delivery_meeting_required"));
    }
    if let Some(dest) = dest {
        company(db, &json!(dest)).await?;
    }
    if let Some(review) = review {
        exchange::check_candidates(db, review, copy == Some(true), &offer["assignee"]).await?;
    }
    let mut course = p["course"].clone();
    let course_ids = if linked || offer.get("topics").is_none() {
        topics(db, course.get("topics"))
            .await
            .map_err(Failure::topics)?
    } else {
        // An unlinked offer with its own topics does not persist the course.
        crate::invoice_repository::import_orders::package::topic_labels(course.get("topics"))?;
        vec![]
    };
    let ids = if offer.get("topics").is_some() {
        topics(db, offer.get("topics"))
            .await
            .map_err(Failure::topics)?
    } else {
        course_ids.clone()
    };
    let (template_id, run_id) = if linked {
        course.as_object_mut().ok_or(BAD)?.remove("topics");
        course["topic_ids"] = json!(course_ids);
        course["owner_organisation_id"] = json!(dest);
        let t = editor::create_record(db, true, course)
            .await
            .map_err(Failure::at_step("course_json_course"))?;
        let r = if run.is_null() {
            None
        } else {
            run["template_id"] = json!(t);
            run["organisation_id"] = json!(dest);
            let r = editor::create_record(db, false, run.take())
                .await
                .map_err(Failure::at_step("course_json_course"))?;
            local_context!(&mut *db, "plan_run" => &r).await?;
            delivery::save(db, dest, &r, &p["run"], offer)
                .await
                .map_err(|error| match error {
                    ReadError::BadRequest => {
                        Failure::Invalid("course_json_delivery_config_invalid")
                    }
                    ReadError::Denied => Failure::Denied("course_json_course"),
                    other => Failure::Storage(other),
                })?;
            Some(r)
        };
        (Some(t), r)
    } else {
        run["title"] = course["title"].clone();
        run["description"] = course["description"].clone();
        (None, None)
    };
    let job = if offer.is_null() {
        None
    } else {
        Some(
            offer::Offer {
                dest: dest.ok_or(BAD)?,
                key,
                publish,
                run: run_id.as_deref(),
                offer,
                ids,
            }
            .save(db, run)
            .await
            .map_err(Failure::at_step("course_json_offer"))?,
        )
    };
    let count = materials::attach(db, key, run_id.as_deref(), job.as_deref(), p)
        .await
        .map_err(Failure::at_step("course_json_material"))?;
    dao::receipt(
        db,
        dao::Receipt {
            request: key,
            digest: digest.bytes(),
            template: template_id.as_deref(),
            run: run_id.as_deref(),
            job: job.as_deref(),
            published: publish,
        },
    )
    .await?;
    let receipt =
        json!({"template_id":template_id,"course_run_id":run_id,"job_id":job,"published":publish});
    let mut detail = receipt.clone();
    detail["file_count"] = json!(count);
    crate::invoice_repository::journal_dao::plan_cat_audit(
        db,
        job.as_deref()
            .or(run_id.as_deref())
            .or(template_id.as_deref())
            .ok_or(BAD)?,
        &detail.to_string(),
    )
    .await?;
    Ok(receipt)
}
