//! One exact job notification arm. The caller owns grouping of whole arms.
use super::super::{Result, key_filter, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, extension::postgres::PgFunc};

const ARRAY_ARMS: &[(&str, &[&str])] = &[
    ("x.kind='chat_message' and x.resource_id", &["chat_message"]),
    (
        "x.kind in ('claim_confirmed', 'claim_cancelled', 'customer_order_lecturer_confirmed') and x.resource_id",
        &[
            "claim_confirmed",
            "claim_cancelled",
            "customer_order_lecturer_confirmed",
        ],
    ),
    (
        "x.kind='session_reminder' and x.resource_id",
        &["session_reminder"],
    ),
    (
        "x.kind in ('assignment_withdrawal_requested', 'assignment_withdrawal_withdrawn', 'assignment_withdrawal_approved', 'assignment_withdrawal_rejected')\n          and x.resource_id",
        &[
            "assignment_withdrawal_requested",
            "assignment_withdrawal_withdrawn",
            "assignment_withdrawal_approved",
            "assignment_withdrawal_rejected",
        ],
    ),
    (
        "x.kind in ('substitution_proposed', 'substitution_closed') and x.resource_id",
        &["substitution_proposed", "substitution_closed"],
    ),
    (
        "x.kind in ('replacement_available', 'replacement_completed') and x.resource_id",
        &["replacement_available", "replacement_completed"],
    ),
    (
        "x.kind='invoice_submitted' and x.resource_id",
        &["invoice_submitted"],
    ),
];

fn kind(labels: &[&str]) -> Expr {
    let field = Expr::col(("x", "kind"));
    let label = |value: &str| Expr::Constant(value.into());
    if let [value] = labels {
        field.eq(label(value))
    } else {
        field.is_in(labels.iter().map(|value| label(value)))
    }
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let resource = Expr::col(("x", "resource_id"));
    if let Some(id) = input
        .strip_prefix("x.kind='course_offer_published' and x.resource_id='")
        .and_then(|tail| tail.strip_suffix("'::uuid"))
        .filter(|id| id.len() == 36)
    {
        return Ok(Some(
            kind(&["course_offer_published"]).and(resource.eq(builder::uuid(&uuid(id)?))),
        ));
    }
    if let Some(id) = input
        .strip_prefix("x.resource_id='")
        .and_then(|tail| {
            tail.strip_suffix(
                "'::uuid and x.kind in('job_matching','job_reopened','job_waitlist_available')",
            )
        })
        .filter(|id| id.len() == 36)
    {
        return Ok(Some(resource.eq(builder::uuid(&uuid(id)?)).and(kind(&[
            "job_matching",
            "job_reopened",
            "job_waitlist_available",
        ]))));
    }
    for &(prefix, labels) in ARRAY_ARMS {
        if let Some(ids) = input
            .strip_prefix(prefix)
            .and_then(|tail| tail.strip_prefix("=any('{"))
            .and_then(|tail| tail.strip_suffix("}'::uuid[])"))
            .filter(|ids| {
                ids.bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b'-' | b','))
            })
        {
            let ids = key_filter::uuid_values(ids)?;
            return Ok(Some(kind(labels).and(resource.eq(PgFunc::any(
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
            )))));
        }
    }
    Ok(None)
}
