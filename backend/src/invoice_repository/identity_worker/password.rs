//! The provider identity and reservation must already be locked. GoTrue
//! performs password changes outside this transaction. Its synchronous
//! post-confirmation hook is the only writer allowed to clear a setup gate.
use super::*;

struct Facts {
    confirmed: bool,
    invited: bool,
    password_present: bool,
    temporary: bool,
    pending: bool,
    fresh: bool,
}

impl Facts {
    fn needs_marker(&self, mode: &str) -> Result<bool> {
        match mode {
            // Accounts explicitly created with passwords use the provider's
            // immutable app metadata. Never substitute editable user metadata.
            "password"
                if self.fresh && self.temporary && self.confirmed && self.password_present =>
            {
                Ok(!self.pending)
            }
            "invite" => {
                // A provider may have confirmed the invitation and completed
                // setup while delivery was being finalized. Never reset a
                // returning user's chosen password or unlock a pending one.
                // A previously confirmed company member may be federated
                // and have no local password. Keep that provider's access.
                if self.pending
                    || (self.confirmed
                        && (self.password_present || (!self.fresh && !self.temporary)))
                {
                    return Ok(false);
                }
                // A random placeholder before confirmation is not proof
                // that the invitee has chosen a password.
                if self.fresh && self.invited {
                    return Ok(true);
                }
                Err(DENIED)
            }
            _ => Err(DENIED),
        }
    }
}

pub(super) async fn before_grant(db: &mut PgConnection, user: &str) -> Result<()> {
    let row = sqlx::query(
        "select mode,confirmed,invited,password_present,temporary,pending,
                registered_at::text,reserved_at::text
           from private.identity_password_facts where target=$1::text::uuid",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    use crate::invoice_repository::period::stamp;
    let facts = Facts {
        confirmed: row.try_get("confirmed")?,
        invited: row.try_get("invited")?,
        password_present: row.try_get("password_present")?,
        temporary: row.try_get("temporary")?,
        pending: row.try_get("pending")?,
        fresh: stamp(row.try_get("registered_at")?)? >= stamp(row.try_get("reserved_at")?)?,
    };
    if facts.needs_marker(row.try_get("mode")?)? {
        sqlx::query(
            "insert into private.identity_password_gate(user_id)
                     values($1::text::uuid) on conflict(user_id) do nothing",
        )
        .bind(user)
        .execute(&mut *db)
        .await?;
        sqlx::query(
            "select user_id from private.identity_password_gate where user_id=$1::text::uuid",
        )
        .bind(user)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    }
    Ok(())
}
