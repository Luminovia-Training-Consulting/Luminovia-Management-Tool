//! Only complete, reconstructed notification groups are eligible here.
//! The parent, receipt and delivery each keep their own table scope.
use super::{Result, academic, appeal, claim_notice, group, key_filter, notice};
use sea_query::{Expr, ExprTrait, Query};

#[derive(Clone, Copy)]
pub(in crate::invoice_repository::deletion_review) enum Origin {
    Notice,
    Organisation,
    Request,
    Claim,
}

impl Origin {
    pub(in crate::invoice_repository::deletion_review) const ALL: [Self; 4] =
        [Self::Notice, Self::Organisation, Self::Request, Self::Claim];

    fn fields(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Notice => ("public", "notifications", "notification_id"),
            Self::Organisation => ("public", "organisations", "organisation_id"),
            Self::Request => ("private", "client_course_requests", "request_id"),
            Self::Claim => ("public", "job_claims", "claim_id"),
        }
    }

    fn prefix(self) -> String {
        let (schema, table, key) = self.fields();
        format!(
            "receipt.{key} in (select receipt_origin.id from {schema}.{table} receipt_origin where "
        )
    }

    pub(in crate::invoice_repository::deletion_review) fn fingerprint(
        self,
        scope: &super::super::Scope,
    ) -> Option<String> {
        let (schema, table, _) = self.fields();
        let origin = scope.selector(&format!("{schema}.{table}"))?;
        Some(format!(
            "{}{})",
            self.prefix(),
            origin.replace("x.", "receipt_origin.")
        ))
    }
}

const OUTBOX: &str =
    "x.notification_id in(select notice.id from public.notifications notice where ";
const RECEIPT: &str =
    " in (select receipt.notification_id from private.customer_order_receipts receipt where ";

pub(in crate::invoice_repository::deletion_review) fn outbox(rule: &str) -> String {
    format!("{OUTBOX}{})", rule.replace("x.", "notice."))
}

pub(in crate::invoice_repository::deletion_review) fn receipt_filters(
    filters: &[String],
) -> (String, String) {
    let suffix = format!("{RECEIPT}{})", filters.join(" or "));
    (
        format!("x.id{suffix}"),
        format!("x.notification_id{suffix}"),
    )
}

fn notice_arm(part: &str) -> Result<Option<Expr>> {
    if let Some(expr) = notice::lower(part)? {
        return Ok(Some(expr));
    }
    if let Some(expr) = claim_notice::arm(part)? {
        return Ok(Some(expr));
    }
    if part.starts_with("x.kind = ") {
        return academic::feedback_or_review(part);
    }
    if part.starts_with("kind=") {
        return appeal::lower(part);
    }
    Ok(None)
}

fn origin_arm(part: &str) -> Result<Option<Expr>> {
    for origin in Origin::ALL {
        let Some(rule) = part
            .strip_prefix(&origin.prefix())
            .and_then(|p| p.strip_suffix(')'))
        else {
            continue;
        };
        if rule.contains("x.") {
            return Ok(None);
        }
        let rule = rule.replace("receipt_origin.", "x.");
        let filter = if matches!(origin, Origin::Notice) {
            group(&rule, notice_arm)?
        } else {
            key_filter::lower(&rule)?
        };
        let Some(filter) = filter else {
            return Ok(None);
        };
        let (schema, table, key) = origin.fields();
        let selected = Query::select()
            .column(("x", "id"))
            .from_as((schema, table), "x")
            .and_where(filter)
            .take();
        return Ok(Some(Expr::col(("receipt", key)).in_subquery(selected)));
    }
    Ok(None)
}

fn delivery_arm(part: &str) -> Result<Option<Expr>> {
    if let Some(rule) = part.strip_prefix(OUTBOX).and_then(|s| s.strip_suffix(')')) {
        if rule.contains("x.") {
            return Ok(None);
        }
        let Some(filter) = group(&rule.replace("notice.", "x."), notice_arm)? else {
            return Ok(None);
        };
        let notices = Query::select()
            .column(("x", "id"))
            .from_as(("public", "notifications"), "x")
            .and_where(filter)
            .take();
        return Ok(Some(
            Expr::col(("x", "notification_id")).in_subquery(notices),
        ));
    }
    if let Some((column, rule)) = part.split_once(RECEIPT) {
        let key = match column {
            "x.id" => "id",
            "x.notification_id" => "notification_id",
            _ => return Ok(None),
        };
        let Some(rule) = rule.strip_suffix(')') else {
            return Ok(None);
        };
        let Some(filter) = group(rule, origin_arm)? else {
            return Ok(None);
        };
        let receipts = Query::select()
            .column(("receipt", "notification_id"))
            .from_as(("private", "customer_order_receipts"), "receipt")
            .and_where(filter)
            .take();
        return Ok(Some(Expr::col(("x", key)).in_subquery(receipts)));
    }
    if part.starts_with("x.notification_id in(") || part.starts_with("x.notification_id in (") {
        return appeal::lower(part);
    }
    notice_arm(part)
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    if !input.contains("kind") && !input.contains(RECEIPT) {
        return Ok(None);
    }
    group(input, delivery_arm)
}
