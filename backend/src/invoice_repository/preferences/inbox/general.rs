use super::*;
use jiff::tz::TimeZone;
use sqlx::postgres::PgRow;
use std::collections::HashMap;
// The exact query is also registered in the reader, so only the current
// cancellation can supply a reason. Never transfer historical audit payloads.
pub(in crate::invoice_repository) const REMOVALS: &str =
    "select r.claim_id::text,r.reason,r.appealable from private.notice_removal_details r
     join unnest($1::text[]::uuid[],$2::text[]::uuid[]) chosen(claim_id,id) using(claim_id,id)";

async fn removals(
    db: &mut PgConnection,
    notices: &[Notice],
) -> Result<HashMap<String, (String, bool)>> {
    let ids = selected(notices, &["claim_cancelled"]);
    let mut result = HashMap::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let mut latest = HashMap::<String, (jiff::Timestamp, String)>::new();
    {
        let mut keys=sqlx::query("select claim_id::text,created_at::text,id::text from private.notice_removal_keys where claim_id=any($1::text[]::uuid[])")
            .bind(ids).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| keys.as_mut().poll_next(cx)).await {
            let row = row?;
            let next = (
                stamp(row.try_get("created_at")?)?,
                row.try_get::<String, _>("id")?,
            );
            let slot = latest
                .entry(row.try_get("claim_id")?)
                .or_insert_with(|| next.clone());
            if next > *slot {
                *slot = next;
            }
        }
    }
    if latest.is_empty() {
        return Ok(result);
    }
    let (claims, events): (Vec<_>, Vec<_>) = latest
        .into_iter()
        .map(|(claim, (_, event))| (claim, event))
        .unzip();
    for row in sqlx::query(REMOVALS)
        .bind(&claims)
        .bind(events)
        .fetch_all(db)
        .await?
    {
        let detail = (
            row.try_get("reason")?,
            row.try_get::<Option<bool>, _>("appealable")?
                .unwrap_or(false),
        );
        if result.insert(row.try_get("claim_id")?, detail).is_some() {
            return Err(ReadError::Invalid);
        }
    }
    if result.len() != claims.len() {
        return Err(ReadError::Conflict);
    }
    Ok(result)
}
pub(super) async fn resolve(
    db: &mut PgConnection,
    scope: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let finance = selected(
        rows,
        &[
            "invoice_review_requested",
            "invoice_exception_available",
            "invoice_exception_revoked",
            "invoice_series_available",
            "invoice_series_revoked",
            "invoice_correction_proposed",
            "invoice_correction_acknowledged",
            "invoice_correction_disputed",
            "invoice_correction_withdrawn",
            "invoice_correction_repayment_recorded",
            "invoice_correction_repayment_voided",
        ],
    );
    let links = series::links(db, &finance).await?;
    for n in rows {
        if let Some(id) = &n.resource
            && let Some(path) = links.get(&(n.kind.clone(), id.clone()))
        {
            out.put(n, path.clone(), "");
        }
    }
    // Resolve each distinct resource once per batch, even for repeated notices.
    macro_rules! group{
 ([$($kind:literal),+],$sql:literal,|$n:ident,$k:ident,$r:ident|$body:block)=>{
 {
 let kinds=&[$($kind),+];
 let ids=selected(rows,kinds);
 if !ids.is_empty(){
 let mut facts=HashMap::<String,PgRow>::new();
 for row in sqlx::query(concat!($sql," where id=any($1::text[]::uuid[])")).bind(ids).fetch_all(&mut *db).await?{
 facts.insert(row.try_get("id")?,row);
 }
 for $n in rows.iter().filter(|n|kinds.contains(&n.kind.as_str())){
 if let Some($k)=$n.resource.as_deref()&&let Some($r)=facts.get($k)$body
 }
 }
 }
 }
 }
    let jobs = selected(
        rows,
        &["job_matching", "job_reopened", "job_waitlist_available"],
    );
    if !jobs.is_empty() {
        let allowed =
            crate::invoice_repository::projection_dao::notice_job_access_for_many_id(&jobs)
                .scalar_all::<String>(&mut *db)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>();
        for n in rows {
            if matches!(
                n.kind.as_str(),
                "job_matching" | "job_reopened" | "job_waitlist_available"
            ) && !n.resource.as_ref().is_some_and(|id| allowed.contains(id))
            {
                out.blocked.insert(n.id.clone());
            }
        }
    }
    group!(
        ["job_matching", "job_reopened", "job_waitlist_available"],
        "select id::text,title,waiting,status from private.notice_jobs",
        |n, k, r| {
            if !out.blocked.contains(&n.id)
                && (n.kind != "job_waitlist_available"
                    || (r.try_get::<bool, _>("waiting")?
                        && r.try_get::<&str, _>("status")? == "published"))
            {
                out.put(n, format!("/jobs/{k}"), r.try_get("title")?);
            }
        }
    );
    let cancellations = removals(db, rows).await?;
    group!(
        ["claim_confirmed", "claim_cancelled"],
        "select id::text,job_id::text,title,visible,replaced,appeal::text,decision,decision_reason from private.notice_claim_facts",
        |n, k, r| {
            let title: &str = r.try_get("title")?;
            if n.kind == "claim_cancelled"
                && let Some((reason, appealable)) = cancellations.get(k)
            {
                let mut item = json!({"href":null,"title":title,"assignment_removed":true,"removal_reason":reason});
                if *appealable {
                    item["appeal_claim_id"] = json!(k);
                    item["appeal_status"] = json!(match (
                        r.try_get::<Option<String>, _>("appeal")?,
                        r.try_get::<Option<bool>, _>("decision")?
                    ) {
                        (None, _) => "available",
                        (_, None) => "pending",
                        (_, Some(true)) => "approved",
                        _ => "rejected",
                    });
                    if let Some(reason) = r.try_get::<Option<&str>, _>("decision_reason")? {
                        item["appeal_decision_reason"] = json!(reason);
                    }
                }
                out.links.insert(n.id.clone(), item);
            } else if n.kind == "claim_cancelled" && r.try_get::<bool, _>("replaced")? {
                out.links.insert(
                    n.id.clone(),
                    json!({"href":null,"title":title,"assignment_replaced":true}),
                );
            } else if r.try_get("visible")? {
                out.put(
                    n,
                    format!("/jobs/{}", r.try_get::<&str, _>("job_id")?),
                    title,
                );
            }
        }
    );
    group!(
        ["course_assignment_removal_appeal"],
        "select id::text,title from private.notice_appeals",
        |n, _id, r| {
            out.put(
                n,
                "/admin/assignments?view=appeals".into(),
                r.try_get("title")?,
            );
        }
    );
    group!(
        ["assignment_change"],
        "select id::text,title from private.notice_changes",
        |n, k, r| {
            if let Some(title) = r.try_get("title")? {
                out.put(n, format!("/changes/{k}"), title);
            }
        }
    );
    group!(
        ["substitution_proposed", "substitution_closed"],
        "select id::text,title,expires_at::text,status from private.notice_substitutions",
        |n, k, r| {
            if n.kind == "substitution_closed"
                || (r.try_get::<&str, _>("status")? == "pending"
                    && stamp(r.try_get("expires_at")?)? > scope.at)
            {
                out.put(
                    n,
                    format!("/jobs?substitution={k}"),
                    r.try_get::<Option<&str>, _>("title")?.unwrap_or_default(),
                );
            }
        }
    );
    group!(
        ["session_reminder"],
        "select id::text,job_id::text,title from private.notice_sessions",
        |n, _id, r| {
            out.put(
                n,
                format!("/jobs/{}", r.try_get::<&str, _>("job_id")?),
                r.try_get("title")?,
            );
        }
    );
    group!(
        ["partial_teaching_replacement"],
        "select id::text,job_id::text,title from private.notice_partial",
        |n, _id, r| {
            out.put(
                n,
                format!("/jobs/{}", r.try_get::<&str, _>("job_id")?),
                r.try_get("title")?,
            );
        }
    );
    group!(
        [
            "assignment_withdrawal_requested",
            "assignment_withdrawal_approved",
            "assignment_withdrawal_rejected",
            "assignment_withdrawal_withdrawn"
        ],
        "select id::text,job_id::text,title from private.notice_withdrawals",
        |n, _id, r| {
            out.put(
                n,
                format!("/jobs/{}", r.try_get::<&str, _>("job_id")?),
                r.try_get("title")?,
            );
        }
    );
    group!(
        ["website_enquiry"],
        "select id::text from private.notice_enquiries",
        |n, k, _row| {
            out.put(n, format!("/enquiries/{k}"), "");
        }
    );
    group!(
        [
            "invoice_received_for_review",
            "invoice_submitted",
            "invoice_approved",
            "invoice_paid",
            "invoice_rejected",
            "invoice_cancelled",
            "invoice_fully_credited",
            "payment_received"
        ],
        "select id::text,number,mine,status from private.notice_invoices",
        |n, k, r| {
            let mine: bool = r.try_get("mine")?;
            if n.kind == "invoice_received_for_review" {
                if !mine && r.try_get::<&str, _>("status")? == "submitted" {
                    out.put(n, format!("/admin/finance?reviewInvoice={k}"), "")
                }
            } else if mine {
                out.put(n, format!("/finance?invoice={k}"), r.try_get("number")?)
            }
        }
    );
    group!(
        ["calendar_invitation"],
        "select id::text,ends_at::text from private.notice_invites",
        |n, k, r| {
            if stamp(r.try_get("ends_at")?)? > scope.at {
                out.put(
                    n,
                    format!("/calendar?invitation={k}#calendar-invitations"),
                    "",
                )
            }
        }
    );
    group!(
        ["support_update"],
        "select id::text,title from private.notice_support",
        |n, k, r| {
            out.put(n, format!("/support/{k}"), r.try_get("title")?);
        }
    );
    group!(
        ["contract_expiring", "contract_available"],
        "select id::text,title from private.notice_contracts",
        |n, _id, r| {
            out.put(n, "/contracts".into(), r.try_get("title")?);
        }
    );
    group!(
        ["forum_reply"],
        "select id::text,title from private.notice_forum",
        |n, k, r| {
            out.put(n, format!("/forum?thread={k}"), r.try_get("title")?);
        }
    );
    group!(
        ["task_assigned", "task_due"],
        "select id::text,title,escalation from private.notice_tasks",
        |n, k, r| {
            let prefix = if r.try_get("escalation")? {
                "escalation"
            } else {
                "task"
            };
            out.put(n, format!("/workbench?{prefix}={k}"), r.try_get("title")?);
        }
    );
    group!(
        ["readiness_task"],
        "select id::text,title,course_run_id::text from private.notice_preparation",
        |n, _id, r| {
            let run: &str = r.try_get("course_run_id")?;
            out.put(n, format!("/readiness/{run}"), r.try_get("title")?);
        }
    );
    group!(
        ["timesheet_reviewed"],
        "select id::text,title,starts_at::text,time_zone from private.notice_timesheets",
        |n, k, r| {
            let zone = TimeZone::get(r.try_get("time_zone")?).map_err(|_| INVALID)?;
            let day = zone.to_datetime(stamp(r.try_get("starts_at")?)?).date();
            let end = day.tomorrow().map_err(|_| INVALID)?;
            out.put(
                n,
                format!("/timesheets?from={day}&until={end}&timesheet={k}"),
                r.try_get("title")?,
            );
        }
    );
    group!(
        [
            "delivery_submitted",
            "delivery_confirmed",
            "delivery_disputed",
            "delivery_correction_requested",
            "delivery_customer_confirmed"
        ],
        "select id::text,session_id::text,title from private.notice_delivery",
        |n, _id, r| {
            let session: &str = r.try_get("session_id")?;
            out.put(
                n,
                format!("/delivery?session={session}"),
                r.try_get("title")?,
            );
        }
    );
    group!(
        ["portal_announcement"],
        "select id::text,title_de,title_en,starts_at::text,ends_at::text from private.notice_announcements",
        |n, k, r| {
            if stamp(r.try_get("starts_at")?)? <= scope.at
                && scope.at < stamp(r.try_get("ends_at")?)?
            {
                out.put(
                    n,
                    format!("/announcements?revision={k}"),
                    r.try_get(if scope.en { "title_en" } else { "title_de" })?,
                );
            }
        }
    );
    group!(
        ["qualification_expiring"],
        "select id::text,label_en,label_de,valid_until::text from private.notice_topics",
        |n, _id, r| {
            let date: &str = r.try_get("valid_until")?;
            if date != "infinity" && date != "-infinity" {
                let left = stamp(date)?.as_microsecond() - scope.at.as_microsecond();
                if (1..=30 * 86400 * 1000000i64).contains(&left) {
                    out.put(
                        n,
                        format!("/people/{}", scope.actor),
                        r.try_get(if scope.en { "label_en" } else { "label_de" })?,
                    );
                }
            }
        }
    );
    let orders = rows
        .iter()
        .filter(|n| {
            matches!(
                n.kind.as_str(),
                "customer_order_submitted" | "customer_order_lecturer_confirmed"
            )
        })
        .map(|n| n.id.as_str())
        .collect::<Vec<_>>();
    if !orders.is_empty() {
        for r in crate::invoice_repository::projection_dao::notice_orders_for_many_id(&orders)
            .row_all(db)
            .await?
        {
            let id: Option<&str> = r.try_get("request_id")?;
            if id.is_none()
                && (!matches!(
                    r.try_get::<Option<&str>, _>("job_status")?,
                    Some("published" | "filled")
                ) || r.try_get::<Option<&str>, _>("assignment_status")? != Some("confirmed"))
            {
                continue;
            }
            if let Some(title) = r.try_get::<Option<&str>, _>(if id.is_some() {
                "request_title"
            } else {
                "job_title"
            })? {
                let path = id
                    .or(r.try_get("linked_id")?)
                    .map_or_else(|| "/client".to_owned(), |k| format!("/client?request={k}"));
                out.links
                    .insert(r.try_get("id")?, json!({"href":path,"title":title}));
            }
        }
    }
    Ok(())
}
