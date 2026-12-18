use super::targets_dao::{self, Source};
use super::*;
use jiff::tz::TimeZone;
use sqlx::postgres::PgRow;
use std::collections::HashMap;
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
        let mut keys = targets_dao::keys(db, &ids);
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
    let expected = latest.len();
    let selected = latest.into_iter().map(|(claim, (_, event))| (claim, event));
    for row in targets_dao::removals(db, selected).await? {
        let detail = (
            row.try_get("reason")?,
            row.try_get::<Option<bool>, _>("appealable")?
                .unwrap_or(false),
        );
        if result.insert(row.try_get("claim_id")?, detail).is_some() {
            return Err(ReadError::Invalid);
        }
    }
    if result.len() != expected {
        return Err(ReadError::Conflict);
    }
    Ok(result)
}
const FINANCE_SERIES_KINDS: &[&str] = &[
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
];

const JOB_NOTICE_KINDS: &[&str] = &["job_matching", "job_reopened", "job_waitlist_available"];
const CLAIM_NOTICE_KINDS: &[&str] = &["claim_confirmed", "claim_cancelled"];
const WITHDRAWAL_NOTICE_KINDS: &[&str] = &[
    "assignment_withdrawal_requested",
    "assignment_withdrawal_approved",
    "assignment_withdrawal_rejected",
    "assignment_withdrawal_withdrawn",
];
const INVOICE_NOTICE_KINDS: &[&str] = &[
    "invoice_received_for_review",
    "invoice_submitted",
    "invoice_approved",
    "invoice_paid",
    "invoice_rejected",
    "invoice_cancelled",
    "invoice_fully_credited",
    "payment_received",
];
const DELIVERY_NOTICE_KINDS: &[&str] = &[
    "delivery_submitted",
    "delivery_confirmed",
    "delivery_disputed",
    "delivery_correction_requested",
    "delivery_customer_confirmed",
];
const ORDER_NOTICE_KINDS: &[&str] = &[
    "customer_order_submitted",
    "customer_order_lecturer_confirmed",
];

// Resolve each distinct resource once per batch, even for repeated notices.
async fn apply_group(
    db: &mut PgConnection,
    rows: &[Notice],
    kinds: &[&str],
    source: Source,
    mut apply: impl FnMut(&Notice, &str, &PgRow) -> Result<()>,
) -> Result<()> {
    let ids = selected(rows, kinds);
    if ids.is_empty() {
        return Ok(());
    }
    let mut facts = HashMap::<String, PgRow>::new();
    for row in targets_dao::facts(db, source, &ids).await? {
        facts.insert(row.try_get("id")?, row);
    }
    for n in rows.iter().filter(|n| kinds.contains(&n.kind.as_str())) {
        if let Some(k) = n.resource.as_deref()
            && let Some(r) = facts.get(k)
        {
            apply(n, k, r)?;
        }
    }
    Ok(())
}

async fn resolve_finance_links(
    db: &mut PgConnection,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let finance = selected(rows, FINANCE_SERIES_KINDS);
    let links = series::links(db, &finance).await?;
    for n in rows {
        if let Some(id) = &n.resource
            && let Some(path) = links.get(&(n.kind.clone(), id.clone()))
        {
            out.put(n, path.clone(), "");
        }
    }
    Ok(())
}

async fn resolve_jobs(db: &mut PgConnection, rows: &[Notice], out: &mut Targets) -> Result<()> {
    let jobs = selected(rows, JOB_NOTICE_KINDS);
    if !jobs.is_empty() {
        let allowed =
            crate::invoice_repository::projection_dao::notice_job_access_for_many_id(&jobs)
                .scalar_all::<String>(&mut *db)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>();
        for n in rows {
            if JOB_NOTICE_KINDS.contains(&n.kind.as_str())
                && !n.resource.as_ref().is_some_and(|id| allowed.contains(id))
            {
                out.blocked.insert(n.id.clone());
            }
        }
    }
    apply_group(db, rows, JOB_NOTICE_KINDS, Source::Jobs, |n, k, r| {
        if !out.blocked.contains(&n.id)
            && (n.kind != "job_waitlist_available"
                || (r.try_get::<bool, _>("waiting")?
                    && r.try_get::<&str, _>("status")? == "published"))
        {
            out.put(n, format!("/jobs/{k}"), r.try_get("title")?);
        }
        Ok(())
    })
    .await
}

async fn resolve_claims(db: &mut PgConnection, rows: &[Notice], out: &mut Targets) -> Result<()> {
    let cancellations = removals(db, rows).await?;
    apply_group(
        db,
        rows,
        CLAIM_NOTICE_KINDS,
        Source::ClaimFacts,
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
            Ok(())
        },
    )
    .await
}

async fn resolve_course_and_job_links(
    db: &mut PgConnection,
    scope: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    apply_group(
        db,
        rows,
        &["course_assignment_removal_appeal"],
        Source::Appeals,
        |n, _id, r| {
            out.put(
                n,
                "/admin/assignments?view=appeals".into(),
                r.try_get("title")?,
            );
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["assignment_change"],
        Source::Changes,
        |n, k, r| {
            if let Some(title) = r.try_get("title")? {
                out.put(n, format!("/changes/{k}"), title);
            }
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["substitution_proposed", "substitution_closed"],
        Source::Substitutions,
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
            Ok(())
        },
    )
    .await?;
    for (kinds, source) in [
        (&["session_reminder"][..], Source::Sessions),
        (&["partial_teaching_replacement"][..], Source::Partial),
        (WITHDRAWAL_NOTICE_KINDS, Source::Withdrawals),
    ] {
        apply_group(db, rows, kinds, source, |n, _id, r| {
            out.put(
                n,
                format!("/jobs/{}", r.try_get::<&str, _>("job_id")?),
                r.try_get("title")?,
            );
            Ok(())
        })
        .await?;
    }
    apply_group(
        db,
        rows,
        &["website_enquiry"],
        Source::Enquiries,
        |n, k, _row| {
            out.put(n, format!("/enquiries/{k}"), "");
            Ok(())
        },
    )
    .await
}

async fn resolve_invoice_and_portal_links(
    db: &mut PgConnection,
    scope: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    apply_group(
        db,
        rows,
        INVOICE_NOTICE_KINDS,
        Source::Invoices,
        |n, k, r| {
            let mine: bool = r.try_get("mine")?;
            if n.kind == "invoice_received_for_review" {
                if !mine && r.try_get::<&str, _>("status")? == "submitted" {
                    out.put(n, format!("/admin/finance?reviewInvoice={k}"), "");
                }
            } else if mine {
                out.put(n, format!("/finance?invoice={k}"), r.try_get("number")?);
            }
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["calendar_invitation"],
        Source::Invites,
        |n, k, r| {
            if stamp(r.try_get("ends_at")?)? > scope.at {
                out.put(
                    n,
                    format!("/calendar?invitation={k}#calendar-invitations"),
                    "",
                );
            }
            Ok(())
        },
    )
    .await?;
    apply_group(db, rows, &["support_update"], Source::Support, |n, k, r| {
        out.put(n, format!("/support/{k}"), r.try_get("title")?);
        Ok(())
    })
    .await?;
    apply_group(
        db,
        rows,
        &["contract_expiring", "contract_available"],
        Source::Contracts,
        |n, _id, r| {
            out.put(n, "/contracts".into(), r.try_get("title")?);
            Ok(())
        },
    )
    .await?;
    apply_group(db, rows, &["forum_reply"], Source::Forum, |n, k, r| {
        out.put(n, format!("/forum?thread={k}"), r.try_get("title")?);
        Ok(())
    })
    .await?;
    apply_group(
        db,
        rows,
        &["task_assigned", "task_due"],
        Source::Tasks,
        |n, k, r| {
            let prefix = if r.try_get("escalation")? {
                "escalation"
            } else {
                "task"
            };
            out.put(n, format!("/workbench?{prefix}={k}"), r.try_get("title")?);
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["readiness_task"],
        Source::Preparation,
        |n, _id, r| {
            let run: &str = r.try_get("course_run_id")?;
            out.put(n, format!("/readiness/{run}"), r.try_get("title")?);
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["timesheet_reviewed"],
        Source::Timesheets,
        |n, k, r| {
            let zone = TimeZone::get(r.try_get("time_zone")?).map_err(|_| INVALID)?;
            let day = zone.to_datetime(stamp(r.try_get("starts_at")?)?).date();
            let end = day.tomorrow().map_err(|_| INVALID)?;
            out.put(
                n,
                format!("/timesheets?from={day}&until={end}&timesheet={k}"),
                r.try_get("title")?,
            );
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        DELIVERY_NOTICE_KINDS,
        Source::Delivery,
        |n, _id, r| {
            let session: &str = r.try_get("session_id")?;
            out.put(
                n,
                format!("/delivery?session={session}"),
                r.try_get("title")?,
            );
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["portal_announcement"],
        Source::Announcements,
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
            Ok(())
        },
    )
    .await?;
    apply_group(
        db,
        rows,
        &["qualification_expiring"],
        Source::Topics,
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
            Ok(())
        },
    )
    .await
}

async fn resolve_orders(db: &mut PgConnection, rows: &[Notice], out: &mut Targets) -> Result<()> {
    let orders = rows
        .iter()
        .filter(|n| ORDER_NOTICE_KINDS.contains(&n.kind.as_str()))
        .map(|n| n.id.as_str())
        .collect::<Vec<_>>();
    if orders.is_empty() {
        return Ok(());
    }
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
    Ok(())
}

pub(super) async fn resolve(
    db: &mut PgConnection,
    scope: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    resolve_finance_links(db, rows, out).await?;
    resolve_jobs(db, rows, out).await?;
    resolve_claims(db, rows, out).await?;
    resolve_course_and_job_links(db, scope, rows, out).await?;
    resolve_invoice_and_portal_links(db, scope, rows, out).await?;
    resolve_orders(db, rows, out).await
}
