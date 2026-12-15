use super::*;
pub(in crate::invoice_repository::jobs) struct Quote {
    pub terms: Value,
    pub context: Value,
    pub contract: Option<String>,
    pub net: Budget,
    pub detail: Option<Value>,
}
fn cash(r: &PgRow, key: &str) -> Result<Option<i64>> {
    r.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
}
fn value(n: Option<i64>) -> Result<Option<Value>> {
    n.map(|v| money(v.into())).transpose()
}
impl Source {
    pub(super) fn quote(&self, person: Person) -> Result<Option<Quote>> {
        let r = &self.row;
        let model = r
            .try_get::<Option<&str>, _>("pricing_mode")?
            .unwrap_or("uncommissioned");
        let role = model == "role_split";
        let version = candidates::terms(r, &person.row)?;
        let Some((net, detail)) =
            Offer::from_times(r, &self.slots.rows, &self.slots.times)?.resolved(&person.row)?
        else {
            return Ok(None);
        };
        let total = cash(r, "gross_total_amount")?;
        let platform = total
            .map(|n| n.checked_sub(net.total).ok_or(INVALID))
            .transpose()?;
        let percent = if role {
            let Ok(points) = crate::platform_split::earned_share(
                total.ok_or(INVALID)?,
                platform.ok_or(INVALID)?,
            ) else {
                return Ok(None);
            };
            Some(money(i128::from(points))?)
        } else {
            value(cash(r, "platform_percent")?)?
        };
        let context = json!({"model":model,"recipient_id":text(&person.row,"id")?,
 "role_discriminator":role.then(||flag(&person.row,"senior")).transpose()?,
 "policy_version":r.try_get::<Option<i32>,_>("policy_version")?,"amount":money(net.rate.into())?,"total_amount":money(net.total.into())?,
 "currency":text(r,"currency")?,"quote_version":version,"organisation_id":r.try_get::<Option<&str>,_>("customer")?,
 "gross_amount":value(cash(r,"gross_amount")?)?,"gross_total_amount":value(total)?,"platform_percent":percent,
 "platform_total_amount":value(platform)?});
        let mut sessions = Vec::new();
        for slot in &self.slots.rows {
            sessions.push(json!({"starts_at":instant(text(slot,"starts_at")?)?,"ends_at":instant(text(slot,"ends_at")?)?}));
        }
        let mut terms = json!({"sessions":sessions,"amount":context["amount"],"total_amount":context["total_amount"],"terms_version":version,"requires_contract":flag(r,"requires_contract")?});
        for field in [
            "title",
            "customer_name",
            "time_zone",
            "delivery_type",
            "location",
            "currency",
            "rate_unit",
            "terms",
        ] {
            terms[field] = json!(text(r, field)?)
        }
        Ok(Some(Quote {
            terms,
            context,
            net,
            detail,
            contract: person.contract,
        }))
    }
    pub(super) fn reconciles(&self, quote: &Quote) -> Result<bool> {
        let r = &self.row;
        if r.try_get::<Option<&str>, _>("ledger")?.is_none() {
            return Ok(true);
        }
        let same = |a: &str, b: &str| -> Result<bool> {
            Ok(r.try_get::<Option<&str>, _>(a)? == r.try_get::<Option<&str>, _>(b)?)
        };
        if !same("customer", "booked_customer")?
            || !same("gross_currency", "booked_currency")?
            || cash(r, "gross_amount")? != cash(r, "booked_rate")?
            || cash(r, "gross_total_amount")? != cash(r, "booked_total")?
        {
            return Ok(false);
        }
        if let Some(detail) = &quote.detail
            && cash(r, "booked_total")? != Some(cents(&detail["customer_total"].to_string())?)
        {
            return Ok(false);
        }
        if quote.context["model"] == "role_split" {
            return Ok(true);
        }
        Ok(cash(r, "platform_percent")? == cash(r, "booked_percent")?
            && cash(r, "platform_total_amount")? == cash(r, "booked_platform")?
            && Some(quote.net.rate) == cash(r, "booked_net")?
            && Some(quote.net.total) == cash(r, "booked_fee")?)
    }
}
