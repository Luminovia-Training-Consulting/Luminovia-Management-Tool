//! Markers are local to the transaction, scoped to approved primary keys and
//! cleared immediately after the corresponding native writes.
use super::{ReadError, mail_worker::recipient::categories};
use sqlx::PgConnection;
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, ReadError>;

// Empty clears the transaction marker. Validate other values before
// canonicalizing them, just like the public device and company requests.
async fn set_identifier(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    if !value.is_empty() {
        crate::identifiers::parse_uuid_bytes(value).map_err(|_| ReadError::BadRequest)?;
    }
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(value.to_ascii_lowercase())
        .execute(db)
        .await?;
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
            sqlx::query("select set_config('luminovia.channel_origin',$1,true),set_config('luminovia.channel_category',$2,true),
                          set_config('luminovia.channel_targets',$3,true)")
             .bind(origin).bind(category).bind(ids).execute(&mut *db).await?;
            let rows=sqlx::query_as::<_,(String,String,Option<String>,Option<String>)>(
              "select id::text,kind,email_choice::text,push_choice::text from private.enqueue_choices")
                .fetch_all(&mut *db).await?;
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
        sqlx::query("select set_config('luminovia.channel_origin','',true),set_config('luminovia.channel_category','',true),
         set_config('luminovia.channel_targets','',true),set_config('luminovia.approved_email',$1,true),
         set_config('luminovia.approved_push',$2,true)").bind(approved.email.join(",")).bind(approved.push.join(",")).execute(db).await?;
        Ok(approved)
    }
}
pub(super) async fn finish(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.approved_email','',true),set_config('luminovia.approved_push','',true)").execute(db).await?;
    Ok(())
}
