//! A reminder and its selected deliveries commit together on the relay connection.
//! One read-only snapshot covers all accounts claimed for this batch.
use super::super::InvoiceRepository;
use super::*;

mod dao;
mod signed_dao;
pub use signed_dao::reminder_signature;

/// Keep the authorization snapshot per recipient, but batch writes on the
/// scoped worker connection. All three columns advance together.
#[derive(Default)]
struct PendingReminders {
    users: Vec<String>,
    kinds: Vec<String>,
    resources: Vec<String>,
}
impl PendingReminders {
    async fn flush(&mut self, db: &mut PgConnection) -> Result<u64> {
        if self.users.is_empty() {
            return Ok(0);
        }
        let ids = signed_dao::insert(db, self).await?;
        let count = ids.len() as u64;
        super::reminder_delivery::enqueue(db, &ids).await?;
        self.users.clear();
        self.kinds.clear();
        self.resources.clear();
        Ok(count)
    }
}

pub(super) async fn refresh(
    db: &mut PgConnection,
    installation: &str,
    reader: &InvoiceRepository,
    limit: i32,
    push: bool,
) -> Result<u64> {
    if !scope(
        db,
        installation,
        if push {
            "refresh_push"
        } else {
            "refresh_email"
        },
        None,
        None,
    )
    .await?
    {
        return Err(DENIED);
    }
    if !(1..=100).contains(&limit) {
        return Err(BAD);
    }
    let reference = super::super::period::calendar_precision(jiff::Timestamp::now())?;
    let at = super::super::period::utc(reference);
    let stale = after(reference, -900)?;
    let mut users = dao::users(db, push, limit, &stale).await?;
    if push && !users.is_empty() {
        users = dao::claim_devices(db, &users, &stale, &at).await?;
        users.sort_unstable();
        users.dedup();
    }
    let Some(first) = users.first() else {
        return Ok(0);
    };
    let window = crate::invoice_repository::reminder_sources::Window::new(reference)?;
    let mut read = recipient::as_recipient(db, reader, first).await?;
    let mut count = 0;
    let mut pending = PendingReminders::default();
    for user in &users {
        if user != first {
            local_context!(&mut *read,
        "request.jwt.claims" => @fixed: json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string(),
    )
                .await?;
        }
        let rows = window.due(&mut read).await?;
        for (kind, resource) in rows {
            pending.users.push(user.clone());
            pending.kinds.push(kind);
            pending.resources.push(resource);
            if pending.users.len() == 1024 {
                count += pending.flush(db).await?;
            }
        }
    }
    read.commit().await?;
    count += pending.flush(db).await?;
    if !push {
        crate::invoice_repository::mutation_dao::update_relay_reminder_email(db, &users, at)
            .await?;
    }
    Ok(count)
}
