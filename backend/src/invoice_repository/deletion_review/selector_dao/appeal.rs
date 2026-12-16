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
}
const KIND: &str = "course_assignment_removal_appeal";
const CLAIMS: &str = " in(select id from public.job_claims where job_id='";
impl Link {
    pub(in crate::invoice_repository::deletion_review) fn fingerprint(self, job: &str) -> String {
        let claims = format!("{CLAIMS}{job}'::uuid)");
        match self {
            Self::Appeal => format!("x.claim_id{claims}"),
            Self::Notice => format!("kind='{KIND}' and resource_id{claims}"),
            Self::Outbox => format!(
                "x.notification_id in(select id from public.notifications where kind='{KIND}' and resource_id{claims})"
            ),
        }
    }

    fn condition(self, job: &str) -> Expr {
        let claims = Query::select()
            .column("id")
            .from(("public", "job_claims"))
            .and_where(Expr::col("job_id").eq(builder::uuid(job)))
            .take();
        if matches!(self, Self::Appeal) {
            return Expr::col(("x", "claim_id")).in_subquery(claims);
        }
        let notice = Expr::col("kind")
            .eq(Expr::Constant(KIND.into()))
            .and(Expr::col("resource_id").in_subquery(claims));
        if matches!(self, Self::Notice) {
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
    let link = if body.starts_with("x.claim_id in(") {
        Link::Appeal
    } else if body.starts_with("kind='course_assignment_removal_appeal'") {
        Link::Notice
    } else if body.starts_with("x.notification_id in(") {
        Link::Outbox
    } else {
        return Ok(None);
    };
    let Some(job) = body.split_once(CLAIMS).and_then(|(_, tail)| tail.get(..36)) else {
        return Ok(None);
    };
    if link.fingerprint(job) != body {
        return Ok(None);
    }
    Ok(Some(link.condition(&uuid(job)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_appeal_guards_are_typed() {
        let id = "00000000-0000-4000-8000-000000000033";
        for link in [Link::Appeal, Link::Notice, Link::Outbox] {
            let rule = link.fingerprint(id);
            assert!(lower(&format!("(({rule}))")).unwrap().is_some());
            for other in [
                format!("{rule} and x.active"),
                rule.replace("job_id", "claim_id"),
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
