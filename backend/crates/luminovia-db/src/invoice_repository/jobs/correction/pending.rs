use super::*;
use crate::invoice_repository::single_capacity::SourceExt as _;

impl Snapshot {
    pub(super) async fn pending(
        &self,
        db: &mut PgConnection,
        changes: &Patch,
        reason: &str,
    ) -> Result<Option<&'static str>> {
        let j = &self.job;
        let key = text(j, "id")?;
        let mut rest = changes.clone();
        for field in FINANCIAL
            .into_iter()
            .chain(["currency", "rate_unit", "requires_contract"])
        {
            rest.remove(field);
        }
        let commercial = rest.len() != changes.len();
        if !rest.is_empty() {
            let metadata = rest
                .keys()
                .all(|s| matches!(s.as_str(), "title" | "description"));
            if !metadata {
                rest.insert(
                    "reason".into(),
                    json!(reason.chars().take(1000).collect::<String>()),
                );
            }
            lifecycle::staff_edit(
                db,
                key,
                if metadata { "edit_metadata" } else { "edit" },
                Value::Object(rest),
            )
            .await?;
        }
        if !commercial {
            return Ok(None);
        }
        if !matches!(text(j, "status")?, "draft" | "published") || flag(j, "history")? {
            return Err(BAD);
        }
        let has = |k: &str| changes.contains_key(k);
        let monetary = FINANCIAL.iter().any(|k| has(k)) || has("currency") || has("rate_unit");
        let contract = changes
            .get("requires_contract")
            .and_then(Value::as_bool)
            .unwrap_or(flag(j, "requires_contract")?);
        if flag(j, "company_internal")? && (contract || monetary) {
            return Err(BAD);
        }
        let currency = changes
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or(text(j, "currency")?);
        let unit = changes
            .get("rate_unit")
            .and_then(Value::as_str)
            .unwrap_or(text(j, "rate_unit")?);
        if !matches!(currency, "EUR" | "AUD" | "USD" | "CHF")
            || !matches!(
                unit,
                "fixed_total" | "per_day" | "per_hour" | "per_teaching_unit"
            )
        {
            return Err(BAD);
        }
        let mut rate = cash(j, "amount")?;
        let mut total = cash(j, "total_amount")?;
        let mut scope = None;
        let mut commission = None;
        if monetary {
            if !flag(j, "commissioned")? {
                if !flag(j, "finance")? {
                    return Err(DENIED);
                }
                if has("gross_amount") || has("gross_total_amount") || has(DAILY) {
                    return Err(BAD);
                }
                if let Some(value) = changes.get("amount") {
                    rate = value.clone();
                }
                if let Some(value) = changes.get("total_amount") {
                    total = value.clone();
                }
                if integer(&rate)? == 0
                    || integer(&total)? == 0
                    || unit == "fixed_total" && integer(&rate)? != integer(&total)?
                {
                    return Err(BAD);
                }
                scope = Some("net");
            } else {
                let gross = flag(j, "gross")?;
                if !gross
                    && (!has(DAILY)
                        || has("gross_amount")
                        || has("gross_total_amount")
                        || has("currency")
                        || has("rate_unit"))
                {
                    return Err(DENIED);
                }
                if has("amount")
                    || has("total_amount")
                    || flag(j, "structured")? && (has("currency") || has("rate_unit"))
                {
                    return Err(BAD);
                }
                let mut params = json!({});
                for field in ["gross_amount", "gross_total_amount"] {
                    params[field] = changes.get(field).cloned().unwrap_or(cash(j, field)?);
                }
                let percent = if has(DAILY) {
                    if !self.daily()? {
                        return Err(DENIED);
                    }
                    params[DAILY] = changes[DAILY].clone();
                    Value::Null
                } else {
                    cash(j, "platform_percent_override")?
                };
                commission = Some((params, percent));
                scope = Some(if gross { "gross" } else { "daily_platform" });
            }
        }
        let (life, terms) =
            crate::invoice_repository::projection_dao::correct_jobs_by_lifecycle_version_list()
                .record_one::<(i32, i32)>(&mut *db)
                .await?;
        let bump = has("currency")
            || has("rate_unit")
            || has("requires_contract")
            || has("amount")
            || has("total_amount");
        let version = terms.checked_add(i32::from(bump)).ok_or(STALE)?;
        local_context!(&mut *db, "offer_revision" => "rust-v1").await?;
        if crate::invoice_repository::jobs::job_revision_dao::reprice(
            crate::invoice_repository::jobs::job_revision_dao::Price {
                unit,
                amount: rate.to_string(),
                total: total.to_string(),
            },
            currency,
            contract,
            version,
            life.checked_add(1).ok_or(STALE)?,
            crate::invoice_repository::single_capacity::Source::Correct
                .capacity(db, key)
                .await?,
        )
        .apply(db)
        .await?
            != 1
        {
            return Err(STALE);
        }
        local_context!(&mut *db, "offer_revision" => "").await?;
        if let Some((params, percent)) = commission {
            pricing::configure(db, key, &params, &percent).await?;
        }
        Ok(scope)
    }
}
