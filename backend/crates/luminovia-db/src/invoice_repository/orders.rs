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

type Candidate = (String, jiff::Timestamp, String);

async fn load_candidates(db: &mut PgConnection) -> Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for r in bounded(wire_read_dao::accounts(db).await?)? {
        let who: String = r.try_get("user_id")?;
        let Some(email) = r.try_get::<Option<&str>, _>("email")?.filter(|s| valid(s)) else {
            continue;
        };
        candidates.push((who, stamp(r.try_get("created_at")?)?, email.to_lowercase()));
    }
    Ok(candidates)
}

async fn recipient(db: &mut PgConnection, actor: Option<&str>) -> Result<Option<String>> {
    let candidates = load_candidates(db).await?;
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

fn order_recipients(
    mut candidates: Vec<Candidate>,
    requester: Option<&str>,
    preferred: Option<&str>,
) -> Vec<String> {
    candidates.sort_by(|(id_a, at_a, email_a), (id_b, at_b, email_b)| {
        let rank = |id: &str, email: &str| {
            (
                requester != Some(id),
                preferred.is_none_or(|target| target != email),
            )
        };
        rank(id_a, email_a)
            .cmp(&rank(id_b, email_b))
            .then_with(|| at_a.cmp(at_b))
            .then_with(|| id_a.cmp(id_b))
    });
    let mut seen = BTreeSet::new();
    candidates
        .into_iter()
        .filter_map(|(id, ..)| seen.insert(id.clone()).then_some(id))
        .collect()
}

async fn recipients(db: &mut PgConnection, actor: Option<&str>) -> Result<Vec<String>> {
    let candidates = load_candidates(db).await?;
    if candidates.len() <= 1 {
        return Ok(candidates.into_iter().map(|(id, ..)| id).collect());
    }
    let contact = preferred_email(db).await?;
    Ok(order_recipients(candidates, actor, contact.as_deref()))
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

#[test]
fn confirmed_recipients_prioritize_requester_then_preferred_then_created_at() {
    let ts = |secs: i64| jiff::Timestamp::from_second(secs).unwrap();
    let candidates = vec![
        (
            "member-late".to_owned(),
            ts(30),
            "late@example.test".to_owned(),
        ),
        (
            "preferred".to_owned(),
            ts(25),
            "pref@example.test".to_owned(),
        ),
        (
            "requester".to_owned(),
            ts(40),
            "req@example.test".to_owned(),
        ),
        (
            "member-early".to_owned(),
            ts(10),
            "early@example.test".to_owned(),
        ),
    ];
    assert_eq!(
        order_recipients(
            candidates.clone(),
            Some("requester"),
            Some("pref@example.test")
        ),
        vec!["requester", "preferred", "member-early", "member-late"]
    );
    assert_eq!(
        order_recipients(candidates, None, Some("pref@example.test")),
        vec!["preferred", "member-early", "member-late", "requester"]
    );
}

async fn send(
    db: &mut PgConnection,
    org: &str,
    requester: Option<&str>,
    key: &str,
    submitted: bool,
) -> Result<()> {
    local_context!(&mut *db, "order_company" => org).await?;
    let users = if submitted {
        let Some(user) = recipient(db, requester).await? else {
            return Ok(());
        };
        vec![user]
    } else {
        let users = recipients(db, requester).await?;
        if users.is_empty() {
            return Ok(());
        }
        users
    };
    let kind = if submitted {
        "customer_order_submitted"
    } else {
        "customer_order_lecturer_confirmed"
    };
    // A previous receipt can belong to another account. Roll back this
    // notice on conflict without granting DELETE on any notification.
    let mut iter = users.iter();
    let Some(primary) = iter.next() else {
        return Ok(());
    };
    let Some(first) = receipt_dao::reserve(db, primary, kind, key, org, submitted).await? else {
        return Ok(());
    };
    let mut reserved = vec![first];
    if !submitted {
        let extra_users: Vec<&str> = iter.map(String::as_str).collect();
        reserved.extend(receipt_dao::reserve_notices(db, &extra_users, kind, key).await?);
    }
    let notice_ids: Vec<String> = reserved.iter().map(|(id, _)| id.clone()).collect();
    let allowed = super::consent_effects::Source::Orders
        .select(db, kind, &notice_ids, &[])
        .await?;
    let approved: BTreeSet<&str> = allowed.email.iter().map(String::as_str).collect();
    let mails: Vec<(&str, &str)> = reserved
        .iter()
        .filter(|(notice, _)| approved.contains(notice.as_str()))
        .map(|(notice, at)| (notice.as_str(), at.as_str()))
        .collect();
    receipt_dao::queue_order_mails(&mut *db, &mails).await?;
    super::consent_effects::finish(db).await?;
    Ok(())
}
