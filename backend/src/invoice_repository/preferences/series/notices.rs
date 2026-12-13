//! Revalidate receipts against the same basis as the series editor. A stale
//! proposal must not become actionable just because an old notice exists.
use super::*;
type Links = BTreeMap<(String, String), String>;
pub(in super::super) async fn links(db: &mut PgConnection, resources: &[&str]) -> Result<Links> {
    let mut out = Links::new();
    if resources.is_empty() {
        return Ok(out);
    }
    let Some((teacher, manager)) =
        sqlx::query_as::<_, (bool, bool)>("select lecturer,finance from private.case_actor")
            .fetch_optional(&mut *db)
            .await?
    else {
        return Ok(out);
    };
    if manager {
        for id in sqlx::query_scalar::<_,String>("select id::text from private.case_requests where status='pending' and id=any($1::text[]::uuid[])")
 .bind(resources).fetch_all(&mut *db).await?{
 out.insert(("invoice_review_requested".into(),id.clone()),format!("/admin/finance?reviewRequest={id}"));
 }
    }
    let rows=sqlx::query("select 'exception' as source,id::text,claim_id::text,basis::text,revoked_at is not null as revoked,
 null::text as kind,null::text as gross_amount,null::text[] as credits,null::boolean as accepted,mine
 from private.series_exceptions where mine and id=any($1::text[]::uuid[])
 union all select 'series',id::text,claim_id::text,basis::text,revoked_at is not null,kind,gross_amount::text,
 credited_payment_ids::text[],null,mine from private.series_approvals where mine and id=any($1::text[]::uuid[])
 union all select 'correction',id::text,claim_id::text,basis::text,withdrawn_at is not null,null,null,
 credited_payment_ids::text[],accepted,mine from private.series_corrections where id=any($1::text[]::uuid[])")
 .bind(resources).fetch_all(&mut *db).await?;
    let facts = load(db, &ids(&rows, "claim_id")?).await?;
    for r in rows {
        let claim = text(&r, "claim_id")?;
        let Some(f) = facts.get(claim) else { continue };
        let id = text(&r, "id")?;
        let revoked = flag(&r, "revoked")?;
        let source = text(&r, "source")?;
        if source == "correction" {
            let response: Option<bool> = r.try_get("accepted")?;
            let (kind, href) = if !f.mine
                && manager
                && !revoked
                && let Some(ok) = response
            {
                (
                    if ok { "acknowledged" } else { "disputed" },
                    format!("/finance?series={claim}"),
                )
            } else if f.mine && teacher {
                let action = if revoked {
                    "withdrawn"
                } else if response.is_none()
                    && f.final_ready()
                    && f.current(&r)?
                    && r.try_get::<Vec<String>, _>("credits")? == f.paid
                {
                    "proposed"
                } else {
                    continue;
                };
                (action, format!("/finance#correction-{id}"))
            } else {
                continue;
            };
            out.insert((format!("invoice_correction_{kind}"), id.into()), href);
        } else if teacher && f.mine {
            let state = if revoked {
                "revoked"
            } else if match source {
                "exception" => !f.invoiced && f.current(&r)?,
                "series" => usable(&r, f)?,
                _ => false,
            } {
                "available"
            } else {
                continue;
            };
            out.insert(
                (format!("invoice_{source}_{state}"), id.into()),
                "/finance".into(),
            );
        }
    }
    if teacher {
        let paid = sqlx::query_as::<_, (String, String, bool)>(
            "select p.id::text,p.correction_id::text,p.voided_at is not null
 from private.series_repayments p join private.series_corrections c on c.id=p.correction_id
 where c.mine and c.withdrawn_at is null and p.id=any($1::text[]::uuid[])",
        )
        .bind(resources)
        .fetch_all(db)
        .await?;
        for (id, correction, voided) in paid {
            let suffix = if voided { "voided" } else { "recorded" };
            out.insert(
                (format!("invoice_correction_repayment_{suffix}"), id),
                format!("/finance#correction-{correction}"),
            );
        }
    }
    Ok(out)
}
