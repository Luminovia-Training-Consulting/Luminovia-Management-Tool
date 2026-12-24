//! Markers are local to the transaction, scoped to approved primary keys and
//! cleared immediately after the corresponding native writes.
use super::{ReadError, mail_worker::recipient::categories};
use sqlx::PgConnection;
use std::collections::BTreeSet;

mod dao;
type Result<T> = std::result::Result<T, ReadError>;

// Empty clears the transaction marker. Validate other values before
// canonicalizing them, just like the public device and company requests.
async fn set_identifier(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    if !value.is_empty() {
        luminovia_domain::identifiers::parse_uuid_bytes(value)
            .map_err(|_| ReadError::BadRequest)?;
    }
    super::context_dao::named(db, key, &value.to_ascii_lowercase()).await?;
    Ok(())
}
pub(super) async fn device(db: &mut PgConnection, id: &str) -> Result<()> {
    set_identifier(db, "luminovia.push_generation", id).await
}

pub(super) async fn epoch(db: &mut PgConnection, company: &str) -> Result<()> {
    set_identifier(db, "luminovia.access_epoch", company).await
}
pub(super) fn next_epoch(old: Option<i32>, version: i32, before: bool, after: bool) -> Result<i32> {
    old.unwrap_or(version)
        .checked_add(i32::from(before != after))
        .ok_or(ReadError::Conflict)
}

pub(super) enum Source {
    Native,
    Reminders,
    Orders,
    Publication,
}

pub(super) struct Approved {
    pub(super) email: Vec<String>,
    pub(super) push: Vec<String>,
}
impl Source {
    pub(super) async fn select(
        self,
        db: &mut PgConnection,
        kind: &str,
        email: &[String],
        push: &[String],
    ) -> Result<Approved> {
        let origin = match self {
            Self::Native => "native",
            Self::Reminders => "reminders",
            Self::Orders => "orders",
            Self::Publication => "publication",
        };
        let category = categories(kind).0;
        let mut wanted = email
            .iter()
            .chain(push.iter())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut approved = Approved {
            email: Vec::new(),
            push: Vec::new(),
        };
        if !wanted.is_empty() {
            let ids = wanted
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(",");
            local_context!(&mut *db,"channel_origin"=>origin,"channel_category"=>category,"channel_targets"=>ids).await?;
            let rows = dao::choices(db, self).await?;
            let mail = email.iter().collect::<BTreeSet<_>>();
            let devices = push.iter().collect::<BTreeSet<_>>();
            for (id, event, e, p) in rows {
                if !wanted.remove(&id) || categories(&event).0 != category {
                    return Err(ReadError::Invalid);
                }
                // Only a literal JSON false suppresses this delivery. Null, a
                // missing setting or a string value retain the default.
                if mail.contains(&id) && e.as_deref() != Some("false") {
                    approved.email.push(id.clone())
                }
                if devices.contains(&id) && p.as_deref() != Some("false") {
                    approved.push.push(id)
                }
            }
            if !wanted.is_empty() {
                return Err(ReadError::Denied);
            }
        }
        local_context!(db,"channel_origin"=>"","channel_category"=>"","channel_targets"=>"",
           "approved_email"=>approved.email.join(","),"approved_push"=>approved.push.join(","))
        .await?;
        Ok(approved)
    }
}
pub(super) async fn finish(db: &mut PgConnection) -> Result<()> {
    local_context!(db,"approved_email"=>"","approved_push"=>"").await?;
    Ok(())
}
