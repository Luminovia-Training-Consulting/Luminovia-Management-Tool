//! Transactional customer receipts. Select one active client account from
//! the agreed organisation. A mismatched link never triggers an email.
use super::{
    ReadError,
    period::{bounded, stamp},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
mod receipt_dao;
pub(super) mod recorded;
mod wire_read_dao;

type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn begin(db: &mut PgConnection) -> Result<()> {
    local_context!(db, "order_receipts" => "rust-v1").await?;
    Ok(())
}
async fn event(db: &mut PgConnection, key: &str) -> Result<()> {
    local_context!(db,
        "order_event" => key,
        "order_receipts" => "",
    )
    .await?;
    Ok(())
}
pub(super) async fn revision(
    db: &mut PgConnection,
    key: &str,
    payload: &Value,
    job: Option<&str>,
) -> Result<()> {
    event(db, key).await?;
    let status = if job.is_some() {
        "published"
    } else {
        "submitted"
    };
    let snapshot =
        json!({"payload":payload,"status":status,"job_id":job,"brief":null,"brief_version":0});
    crate::invoice_repository::insert_dao::order_revisions(
        &mut *db,
        key,
        status,
        snapshot.to_string(),
    )
    .await?;
    if job.is_none() {
        let (org, actor): (String, String) =
            crate::invoice_repository::projection_dao::order_request_for_id(key)
                .record_one(&mut *db)
                .await?;
        send(db, &org, Some(&actor), key, true).await?;
    }
    Ok(())
}

pub(super) async fn confirmed(db: &mut PgConnection, key: &str) -> Result<()> {
    event(db, key).await?;
    let rows = bounded(wire_read_dao::confirmed_rows(db).await?)?;
    let companies = rows
        .iter()
        .filter_map(|(org, _)| org.as_deref())
        .collect::<BTreeSet<_>>();
    if companies.len() != 1 {
        return Ok(());
    }
    let requester = rows.iter().find_map(|(_, who)| who.as_deref());
    send(
        db,
        companies.first().ok_or(ReadError::Invalid)?,
        requester,
        key,
        false,
    )
    .await
}

fn valid(email: &str) -> bool {
    if email.chars().count() > 254
        || email
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<> ,;".contains(c))
    {
        return false;
    }
    let Some((local, host)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !host.contains('@')
        && host.len() > 2
        && host.as_bytes()[1..host.len() - 1].contains(&b'.')
}
async fn preferred_email(db: &mut PgConnection) -> Result<Option<String>> {
    let preferred = crate::invoice_repository::projection_dao::order_settings()
        .scalar_optional::<Option<String>>(&mut *db)
        .await?;
    // Explicitly clearing the contact disables the implicit default.
    let target = match preferred {
        Some(configured) => configured,
        None => wire_read_dao::newest_contact(db).await?,
    };
    let contact = if let Some(id) = target {
        crate::invoice_repository::projection_dao::order_contacts_for_id(&id)
            .scalar_optional::<Option<String>>(&mut *db)
            .await?
            .flatten()
            .map(|email| email.to_lowercase())
    } else {
        None
    };
    Ok(contact)
}

// The requester outranks a preferred contact. If there is no tie, resolving
// the organisation's address book (two additional scoped queries) cannot
// affect delivery. Keep validating every returned account before deciding.
fn unambiguous<'a>(ids: impl Iterator<Item = &'a str>, requester: Option<&str>) -> Option<&'a str> {
    let mut ids = ids.peekable();
    let first = ids.next()?;
    if Some(first) == requester || ids.peek().is_none() {
        return Some(first);
    }
    ids.find(|id| Some(*id) == requester)
}

async fn recipient(db: &mut PgConnection, actor: Option<&str>) -> Result<Option<String>> {
    let mut candidates = Vec::new();
    for r in bounded(wire_read_dao::accounts(db).await?)? {
        let who: String = r.try_get("user_id")?;
        let Some(email) = r.try_get::<Option<&str>, _>("email")?.filter(|s| valid(s)) else {
            continue;
        };
        candidates.push((who, stamp(r.try_get("created_at")?)?, email.to_lowercase()));
    }
    if candidates.is_empty() {
        return Ok(None);
    }
    if let Some(id) = unambiguous(candidates.iter().map(|(id, ..)| id.as_str()), actor) {
        return Ok(Some(id.to_owned()));
    }
    let contact = preferred_email(db).await?;
    Ok(candidates
        .into_iter()
        .map(|(id, at, email)| (contact.as_ref().is_some_and(|s| *s != email), at, id))
        .min()
        .map(|(_, _, id)| id))
}

#[test]
fn address_book_is_needed_only_to_break_a_tie_without_the_requester() {
    assert_eq!(unambiguous([].into_iter(), None), None);
    assert_eq!(unambiguous(["a"].into_iter(), Some("b")), Some("a"));
    let ids = ["a", "b", "c"];
    for who in ids {
        assert_eq!(unambiguous(ids.into_iter(), Some(who)), Some(who));
    }
    assert_eq!(unambiguous(ids.into_iter(), None), None);
    assert_eq!(unambiguous(ids.into_iter(), Some("missing")), None);
}
async fn send(
    db: &mut PgConnection,
    org: &str,
    requester: Option<&str>,
    key: &str,
    submitted: bool,
) -> Result<()> {
    local_context!(&mut *db, "order_company" => org).await?;
    let Some(user) = recipient(db, requester).await? else {
        return Ok(());
    };
    let kind = if submitted {
        "customer_order_submitted"
    } else {
        "customer_order_lecturer_confirmed"
    };
    // A previous receipt can belong to another account. Roll back this
    // notice on conflict without granting DELETE on any notification.
    if let Some((notice, at)) = receipt_dao::reserve(db, &user, kind, key, org, submitted).await? {
        let allowed = super::consent_effects::Source::Orders
            .select(db, kind, std::slice::from_ref(&notice), &[])
            .await?;
        if !allowed.email.is_empty() {
            crate::invoice_repository::insert_dao::order_mail(&mut *db, &notice, &at).await?;
        }
        super::consent_effects::finish(db).await?;
    }
    Ok(())
}
