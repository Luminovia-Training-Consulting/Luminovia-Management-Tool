use super::*;
use crate::invoice_repository::records::cents;
pub(super) async fn lock(db: &mut PgConnection, run: Option<&str>) -> Result<()> {
    let teachers = sqlx::query_scalar::<_, String>(
        "select lecturer_id::text from private.consent_requests order by lecturer_id limit 21",
    )
    .fetch_all(&mut *db)
    .await?;
    if teachers.is_empty() || teachers.len() > 20 {
        return Err(STALE);
    }
    for teacher in teachers.into_iter().collect::<BTreeSet<_>>() {
        advisory(db, &teacher).await?;
        advisory(db, &format!("invoice:{teacher}")).await?;
    }
    sqlx::query("select user_id from private.replan_topics order by user_id,topic_id for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.replan_jobs order by id for update")
        .fetch_all(&mut *db)
        .await?;
    if let Some(run) = run {
        sqlx::query("select id from private.replan_runs for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(STALE)?;
        advisory(db, &format!("course-readiness:{run}")).await?;
        advisory(db, &format!("training-delivery:{run}")).await?;
    }
    sqlx::query("select id from private.replan_claims order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query(
        "select id from private.replan_slots where released_at is null order by id for update",
    )
    .fetch_all(&mut *db)
    .await?;
    sqlx::query("select id from private.replan_courses order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.replan_offers order by id for update")
        .fetch_all(db)
        .await?;
    Ok(())
}
fn numeric(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}
async fn record(
    db: &mut PgConnection,
    c: &Case,
    s: &Source,
    manager: &str,
    direct: bool,
) -> Result<String> {
    let version = c.original["amendment_version"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .and_then(|i| i.checked_add(1))
        .ok_or(INVALID)?;
    sqlx::query("select set_config('luminovia.financial_amendment','rust-v1',true)")
        .execute(&mut *db)
        .await?;
    let key = sqlx::query_scalar::<_, String>(
        crate::invoice_repository::business_activity::CREATED_REPLAN_AMENDMENTS,
    )
    .bind(&c.claim)
    .bind(&c.key)
    .bind(version)
    .bind(s.encoded()?)
    .bind(c.proposed.to_string())
    .bind(manager)
    .bind(&c.teacher)
    .bind(if direct {
        "staff_correction"
    } else {
        "consented"
    })
    .fetch_one(&mut *db)
    .await?;
    sqlx::query("select set_config('luminovia.financial_amendment','',true)")
        .execute(&mut *db)
        .await?;
    if s.commissioned && amounts::changed(&c.original, &c.proposed)? {
        let gross = cents(text(&s.row, "gross_amount")?)?;
        let budget = cents(text(&s.row, "gross_total_amount")?)?;
        let rate = amounts::amount(&c.proposed["amount"])?;
        let total = amounts::amount(&c.proposed["total_amount"])?;
        if budget <= 0 || rate > gross || total > budget {
            return Err(BAD);
        }
        let share = i64::try_from(
            (i128::from(budget - total) * 10000 + i128::from(budget / 2)) / i128::from(budget),
        )
        .map_err(|_| INVALID)?;
        sqlx::query("insert into private.replan_ledger(amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::numeric,$6::text::numeric,$7::text::numeric,$8::text::numeric,$9::text::numeric,$10::text::numeric,$11::text::numeric)")
 .bind(&key).bind(&c.claim).bind(text(&s.row,"ledger_company")?).bind(text(&s.row,"gross_currency")?)
 .bind(numeric(gross)).bind(numeric(budget)).bind(numeric(rate)).bind(numeric(total)).bind(numeric(gross-rate)).bind(numeric(budget-total)).bind(numeric(share)).execute(db).await?;
    }
    Ok(key)
}
async fn update(db: &mut PgConnection, c: &Case, shared: bool, commissioned: bool) -> Result<()> {
    let p = &c.proposed;
    let field = |k: &str| p[k].as_str().ok_or(BAD);
    sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
        .execute(&mut *db)
        .await?;
    let rows = sqlx::query(
        "select id::text,lifecycle_version,terms_version from private.replan_jobs order by id",
    )
    .fetch_all(&mut *db)
    .await?;
    if rows.is_empty() || !shared && rows.len() != 1 {
        return Err(STALE);
    }
    for r in rows {
        let next = |k: &str| r.try_get::<i32, _>(k)?.checked_add(1).ok_or(STALE);
        let life = next("lifecycle_version")?;
        let terms = next("terms_version")?;
        let job = text(&r, "id")?;
        let result = if shared {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_JOBS)
                .bind(job)
                .bind(life)
                .bind(terms)
                .bind(
                    crate::invoice_repository::single_capacity::Source::Replan
                        .capacity(db, job)
                        .await?,
                )
                .execute(&mut *db)
                .await?
        } else if commissioned {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_JOBS_2,
            )
            .bind(job)
            .bind(life)
            .bind(terms)
            .bind(field("location")?)
            .bind(field("scope")?)
            .bind(field("terms")?)
            .bind(
                crate::invoice_repository::single_capacity::Source::Replan
                    .capacity(db, job)
                    .await?,
            )
            .execute(&mut *db)
            .await?
        } else {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_JOBS_3,
            )
            .bind(job)
            .bind(life)
            .bind(terms)
            .bind(field("location")?)
            .bind(field("scope")?)
            .bind(field("terms")?)
            .bind(field("rate_unit")?)
            .bind(numeric(amounts::amount(&p["amount"])?))
            .bind(numeric(amounts::amount(&p["total_amount"])?))
            .bind(
                crate::invoice_repository::single_capacity::Source::Replan
                    .capacity(db, job)
                    .await?,
            )
            .execute(&mut *db)
            .await?
        };
        if result.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    sqlx::query("select set_config('luminovia.offer_revision','',true)")
        .execute(&mut *db)
        .await?;
    if shared {
        return Ok(());
    }
    if let Some(run) = c.original["course_run_id"].as_str() {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_RUNS)
            .bind(field("location")?)
            .bind(run)
            .execute(&mut *db)
            .await?;
        if c.original["delivery_type"] == "online" && p["location"] != c.original["location"] {
            let old = sqlx::query_scalar::<_, i32>(
                "select version from private.replan_readiness for update",
            )
            .fetch_optional(&mut *db)
            .await?;
            if let Some(n) = old {
                sqlx::query(crate::activity_facts_sql::REPLAN_UPDATE)
                    .bind(field("location")?)
                    .bind(n.checked_add(1).ok_or(STALE)?)
                    .bind(utc(Timestamp::now()))
                    .execute(&mut *db)
                    .await?;
            } else {
                sqlx::query(crate::activity_facts_sql::REPLAN_INSERT)
                    .bind(run)
                    .bind(field("location")?)
                    .execute(&mut *db)
                    .await?;
            }
            sqlx::query("insert into private.replan_ready_events(course_run_id,actor_id,action,details) values($1::text::uuid,auth.uid(),'assignment_amendment',$2::text::jsonb)").bind(run).bind(json!({"change_id":c.key}).to_string()).execute(db).await?;
        }
    }
    Ok(())
}

pub(super) async fn commit(
    db: &mut PgConnection,
    a: &Actor,
    members: &[Case],
    req: &str,
    action: &str,
    note: &str,
) -> Result<()> {
    let first = members.first().ok_or(STALE)?;
    let shared = first.group.is_some();
    let direct = action == "apply_direct_correction";
    let run = first.original["course_run_id"].as_str();
    let course = if let Some(run) = run {
        Some(
            schedule::load(db, vec![run.to_owned()])
                .await?
                .remove(run)
                .ok_or(STALE)?,
        )
    } else {
        None
    };
    if shared {
        if direct {
            return Err(DENIED);
        }
        group::validate(db, members, course.as_ref().ok_or(STALE)?).await?;
    } else if members.len() != 1 || course.as_ref().is_some_and(schedule::Course::group) {
        return Err(STALE);
    }
    let keys = members.iter().map(|r| r.claim.clone()).collect::<Vec<_>>();
    let sources = source::load(db, &keys).await?;
    for c in members {
        let s = sources.get(&c.claim).ok_or(STALE)?;
        c.fresh(s)?;
        target(db, &c.claim).await?;
        let money = amounts::changed(&c.original, &c.proposed)?;
        if money && !s.authority(a) {
            return Err(DENIED);
        }
        if direct {
            // Inline staff edits already apply in their originating transaction.
            if c.staff_direct
                || !a.correction
                || c.requester != a.id
                || c.customer
                || c.status != "draft"
            {
                return Err(DENIED);
            }
            let eligible = s.correction(a, false)?;
            if !detail::direct_only(
                &c.original,
                &c.proposed,
                eligible && s.authority(a),
                eligible && s.editable(course.as_ref())?,
                money,
            )? {
                return Err(DENIED);
            }
        } else if !c.consented() {
            return Err(DENIED);
        }
        if c.direct() {
            let patch = if let Some(key) = c.proposed.get("retire_session_id") {
                json!({"retire_session_id":key})
            } else if c.proposed.get("direct_fee_correction").is_some() {
                json!({"direct_fee_correction":true,"amount":c.proposed["amount"],"total_amount":c.proposed["total_amount"],"rate_unit":c.proposed["rate_unit"]})
            } else {
                json!({"direct_schedule_correction":true,"sessions":c.proposed["sessions"]})
            };
            if draft::proposal(s, a, course.as_ref(), &patch, false)? != c.proposed {
                return Err(STALE);
            }
        } else {
            let mut patch = c.proposed.clone();
            for name in [
                "claim_id",
                "job_id",
                "course_run_id",
                "lecturer_id",
                "title",
                "time_zone",
                "delivery_type",
                "currency",
            ] {
                patch.as_object_mut().ok_or(INVALID)?.remove(name);
            }
            if validation::normalize(&c.original, &patch)? != c.proposed {
                return Err(STALE);
            }
        }
        validation::validate(db, s, &c.proposed, course.as_ref(), false).await?;
        validation::commission(s, &c.proposed)?;
    }
    let changed = first.proposed["sessions"] != first.original["sessions"];
    if changed {
        calendar::plan(db, first).await?;
    }
    for c in members {
        let s = sources.get(&c.claim).ok_or(STALE)?;
        let manager = if direct {
            a.id.as_str()
        } else {
            c.manager.as_deref().ok_or(DENIED)?
        };
        let amendment = record(db, c, s, manager, direct).await?;
        if c.proposed["cancel"] == true {
            release::cancel_amendment(db, &c.claim, &c.reason, req).await?;
        } else if changed {
            calendar::assign(db, c, &amendment).await?;
        }
    }
    if first.proposed["cancel"] != true {
        update(
            db,
            first,
            shared,
            sources.get(&first.claim).ok_or(STALE)?.commissioned,
        )
        .await?;
    }
    for c in members {
        c.finish(db, "applied", action, note, !shared).await?;
    }
    if shared {
        group::announce(db, run.ok_or(STALE)?).await?;
    }
    Ok(())
}
