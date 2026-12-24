//! Course assignment appeals must belong to a claim on the job. A notification
//! must also have the appeal kind before its dependent deliveries qualify.
use super::super::{Result, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query};

#[derive(Clone, Copy)]
pub(in crate::invoice_repository::deletion_review) enum Link {
    Appeal,
    Notice,
    Outbox,
    ClaimNotice,
    ClaimOutbox,
}
const KIND: &str = "course_assignment_removal_appeal";
const CLAIMS: &str = " in(select id from public.job_claims where job_id='";
impl Link {
    pub(in crate::invoice_repository::deletion_review) fn fingerprint(self, id: &str) -> String {
        let claims = format!("{CLAIMS}{id}'::uuid)");
        match self {
            Self::ClaimNotice => format!("kind='{KIND}' and resource_id='{id}'::uuid"),
            Self::ClaimOutbox => format!(
                "x.notification_id in (select id from public.notifications where {})",
                Self::ClaimNotice.fingerprint(id)
            ),
            Self::Appeal => format!("x.claim_id{claims}"),
            Self::Notice => format!("kind='{KIND}' and resource_id{claims}"),
            Self::Outbox => format!(
                "x.notification_id in(select id from public.notifications where kind='{KIND}' and resource_id{claims})"
            ),
        }
    }

    fn condition(self, id: &str) -> Expr {
        let resource = Expr::col("resource_id");
        let matches = match self {
            Self::ClaimNotice | Self::ClaimOutbox => resource.eq(builder::uuid(id)),
            _ => {
                let claims = Query::select()
                    .column("id")
                    .from(("public", "job_claims"))
                    .and_where(Expr::col("job_id").eq(builder::uuid(id)))
                    .take();
                if matches!(self, Self::Appeal) {
                    return Expr::col(("x", "claim_id")).in_subquery(claims);
                }
                resource.in_subquery(claims)
            }
        };
        let notice = Expr::col("kind")
            .eq(Expr::Constant(KIND.into()))
            .and(matches);
        if matches!(self, Self::Notice | Self::ClaimNotice) {
            return notice;
        }
        Expr::col(("x", "notification_id")).in_subquery(
            Query::select()
                .column("id")
                .from(("public", "notifications"))
                .and_where(notice)
                .take(),
        )
    }
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let mut body = input;
    while let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        body = inner;
    }
    let (link, marker) = if body.starts_with("x.claim_id in(") {
        (Link::Appeal, CLAIMS)
    } else if body.starts_with("kind='course_assignment_removal_appeal'") {
        if body.contains("resource_id='") {
            (Link::ClaimNotice, "resource_id='")
        } else {
            (Link::Notice, CLAIMS)
        }
    } else if body.starts_with("x.notification_id in(") {
        (Link::Outbox, CLAIMS)
    } else if body.starts_with("x.notification_id in (") {
        (Link::ClaimOutbox, "resource_id='")
    } else {
        return Ok(None);
    };
    let Some(id) = body.split_once(marker).and_then(|(_, tail)| tail.get(..36)) else {
        return Ok(None);
    };
    if link.fingerprint(id) != body {
        return Ok(None);
    }
    Ok(Some(link.condition(&uuid(id)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_appeal_guards_are_typed() {
        let id = "00000000-0000-4000-8000-000000000033";
        for link in [
            Link::Appeal,
            Link::Notice,
            Link::Outbox,
            Link::ClaimNotice,
            Link::ClaimOutbox,
        ] {
            let rule = link.fingerprint(id);
            assert!(lower(&format!("(({rule}))")).unwrap().is_some());
            for other in [
                format!("{rule} and x.active"),
                rule.replace("::uuid", "::text"),
                format!("{rule} or {rule}"),
            ] {
                assert!(lower(&other).unwrap().is_none());
            }
        }
        assert!(
            lower(&Link::Outbox.fingerprint(id).replace(KIND, "job_matching"))
                .unwrap()
                .is_none()
        );
    }
}
