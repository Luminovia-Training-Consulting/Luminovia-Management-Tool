//! Claim notifications are scoped either directly or through a session.
use super::super::{Result, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query};

const CONFIRM_KIND: &str = "kind in('claim_confirmed','claim_cancelled')";
const SESSION_KIND: &str = "kind='session_reminder'";
const SESSION_FROM: &str =
    "resource_id in(select id from public.assignment_sessions where claim_id='";

pub(in crate::invoice_repository::deletion_review) fn fingerprint(id: &str) -> String {
    format!(
        "(x.resource_id='{id}'::uuid and x.{CONFIRM_KIND}) or (x.{SESSION_KIND} and x.{SESSION_FROM}{id}'::uuid))"
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Confirmation,
    Session,
}

impl Link {
    fn condition(self, alias: &'static str, id: &str) -> Expr {
        let resource = Expr::col((alias, "resource_id"));
        let kind = Expr::col((alias, "kind"));
        match self {
            Self::Confirmation => resource.eq(builder::uuid(id)).and(kind.is_in([
                Expr::Constant("claim_confirmed".into()),
                Expr::Constant("claim_cancelled".into()),
            ])),
            Self::Session => kind.eq(Expr::Constant("session_reminder".into())).and(
                resource.in_subquery(
                    Query::select()
                        .column("id")
                        .from(("public", "assignment_sessions"))
                        .and_where(Expr::col("claim_id").eq(builder::uuid(id)))
                        .take(),
                ),
            ),
        }
    }
}

fn leaf(input: &str) -> Option<(&'static str, Link, &str)> {
    let (alias, body) = input
        .strip_prefix("x.")
        .map(|body| ("x", body))
        .or_else(|| input.strip_prefix("y.").map(|body| ("y", body)))?;
    if let Some((id, kind)) = body
        .strip_prefix("resource_id='")
        .and_then(|body| body.split_once("'::uuid and "))
        && kind
            .strip_prefix(alias)
            .and_then(|rule| rule.strip_prefix('.'))
            == Some(CONFIRM_KIND)
            && id.len() == 36
        {
            return Some((alias, Link::Confirmation, id));
        }
    let body = body.strip_prefix(SESSION_KIND)?.strip_prefix(" and ")?;
    let id = body
        .strip_prefix(alias)?
        .strip_prefix('.')?
        .strip_prefix(SESSION_FROM)?
        .strip_suffix("'::uuid)")?;
    (id.len() == 36).then_some((alias, Link::Session, id))
}

pub(super) fn arm(input: &str) -> Result<Option<Expr>> {
    leaf(input)
        .map(|(alias, link, id)| Ok(link.condition(alias, &uuid(id)?)))
        .transpose()
}

pub(super) fn lower(mut input: &str) -> Result<Option<Expr>> {
    while let Some(inner) = input.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        input = inner;
    }
    let Some((left, right)) = input.split_once(") or (") else {
        return Ok(None);
    };
    let (Some((alias, Link::Confirmation, id)), Some((session_alias, Link::Session, session_id))) =
        (leaf(left), leaf(right))
    else {
        return Ok(None);
    };
    if (alias, id) != (session_alias, session_id) {
        return Ok(None);
    }
    let id = uuid(id)?;
    Ok(Some(
        Link::Confirmation
            .condition(alias, &id)
            .or(Link::Session.condition(alias, &id)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_claim_rules_keep_their_alias_and_claim() {
        let id = "00000000-0000-4000-8000-000000000001";
        let other = "00000000-0000-4000-8000-000000000002";
        let rule = fingerprint(id);
        assert!(lower(&rule).unwrap().is_some());
        assert!(
            lower(&format!("(({rule}))").replace("x.", "y."))
                .unwrap()
                .is_some()
        );
        assert!(lower(&rule.replacen(id, other, 1)).unwrap().is_none());
        assert!(lower(&format!("{rule} and x.active")).unwrap().is_none());
        for leaf in rule[1..rule.len() - 1].split(") or (") {
            assert!(arm(leaf).unwrap().is_some());
            assert!(arm(&format!("{leaf} and x.active")).unwrap().is_none());
        }
    }
}
