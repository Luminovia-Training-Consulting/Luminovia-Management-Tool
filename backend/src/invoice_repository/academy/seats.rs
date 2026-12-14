//! All seat consumers use the same matching rules. Write callers already
//! hold the installation and seat revision locks. Stream one statement snapshot
//! so even a large installation never needs a partial result or a row cap.
use super::{DENIED, INVALID, Result};
use sqlx::{PgConnection, Row, postgres::PgRow};

pub(crate) struct Usage {
    pub(crate) limit: i64,
    pub(crate) occupied: i64,
    pub(crate) reserved: bool,
}
impl Usage {
    pub(crate) fn full(&self) -> bool {
        self.occupied >= self.limit
    }
}

pub(crate) async fn signed(db: &mut PgConnection) -> Result<Usage> {
    usage(
        db,
        "select kind,seat_limit,token::text as request_key,
        bound,holder_id,holder_email,holder_new,member_id,member_email,member_new
        from private.academy_seat_facts order by token",
        None,
    )
    .await
}

pub(crate) async fn worker(db: &mut PgConnection) -> Result<Usage> {
    usage(
        db,
        "select kind,seat_limit,token::text as request_key,
        bound,holder_id,holder_email,holder_new,member_id,member_email,member_new
        from private.identity_seat_facts order by token",
        None,
    )
    .await
}

#[derive(Default)]
struct Seats {
    limit: Option<i64>,
    occupied: i64,
    reserved: bool,
    request: Option<String>,
    matched: bool,
}
impl Seats {
    fn occupy(&mut self) -> Result<()> {
        self.occupied = self.occupied.checked_add(1).ok_or(INVALID)?;
        Ok(())
    }
    fn finish_request(&mut self) -> Result<()> {
        if self.request.take().is_some() && !self.matched {
            self.occupy()?;
        }
        self.matched = false;
        Ok(())
    }
    fn add(&mut self, row: PgRow) -> Result<()> {
        match row.try_get::<&str, _>("kind")? {
            "licence" if self.limit.is_none() => {
                self.limit = Some(row.try_get::<Option<i64>, _>("seat_limit")?.ok_or(DENIED)?);
            }
            "holder" => self.occupy()?,
            kind @ ("request" | "operator_request") => {
                let key: &str = row.try_get("request_key")?;
                if self.request.as_deref() != Some(key) {
                    self.finish_request()?;
                    self.request = Some(key.to_owned());
                }
                // A stored user ID takes precedence over any email match.
                // A reactivation target may be inactive and absent from the
                // occupied holders, so check it independently.
                let yes = |field: &str| {
                    row.try_get::<Option<bool>, _>(field)
                        .map(|v| v == Some(true))
                };
                if row.try_get::<bool, _>("bound")? {
                    self.matched |= yes("holder_id")?;
                    self.reserved |= yes("member_id")?;
                } else if kind == "operator_request" {
                    // The local operator receives only timestamps for matching
                    // holders. A request may have several matching identities.
                    if let (Some(created), Some(requested)) = (
                        row.try_get::<Option<&str>, _>("holder_created")?,
                        row.try_get::<Option<&str>, _>("requested")?,
                    ) {
                        let parse = super::super::period::stamp;
                        self.matched |= parse(created)? >= parse(requested)?;
                    }
                } else {
                    self.matched |= yes("holder_email")? && yes("holder_new")?;
                    self.reserved |= yes("member_email")? && yes("member_new")?;
                }
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
}

async fn usage(
    db: &mut PgConnection,
    query: &'static str,
    installation: Option<&str>,
) -> Result<Usage> {
    let mut seats = Seats::default();
    let mut statement = sqlx::query(query);
    if let Some(id) = installation {
        statement = statement.bind(id);
    }
    // A single stream avoids DECLARE/CLOSE, per-page round trips and
    // session-local cursor name collisions on pooled connections.
    let mut rows = statement.fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        seats.add(row?)?;
    }
    seats.finish_request()?;
    Ok(Usage {
        limit: seats.limit.ok_or(DENIED)?,
        occupied: seats.occupied,
        reserved: seats.reserved,
    })
}

/// Dedicated offline operator only. Requires direct table privileges and
/// an already locked installation or a read-only inventory snapshot.
/// No HTTP or service-role grant is added.
pub async fn installation_occupancy(
    db: &mut PgConnection,
    installation: &str,
) -> std::result::Result<i64, super::ReadError> {
    let seats = usage(db, " with scope as materialized (
   select i.installation_id,(l.terms #>> '{limits,seat_count}')::bigint seat_limit
   from private.installation_identity i join private.installation_verified_licence l using(installation_id)
   where i.singleton and i.edition<>'internal' and i.installation_id=$1::text::uuid
 ), holders as materialized (
   select u.id,lower(u.email) email,u.created_at from auth.users u join public.profiles p on p.id=u.id and p.active
   where exists(select from scope) and exists(select from public.user_roles r where r.user_id=u.id)
 ), requests as materialized (
   select q.id token,q.user_id,q.email,q.created_at
   from private.academy_account_requests q join scope s using(installation_id) where q.status in ('reserved','cleanup')
 )
 select 'licence'::text kind,seat_limit,null::text request_key,null::boolean bound,
  null::boolean holder_id,null::boolean member_id,null::text holder_created,null::text requested from scope
 union all select 'holder',null,null,null,null,null,null,null from holders
 union all select 'operator_request',null,q.token::text,q.user_id is not null,
   by_id.id is not null,null,by_mail.created_at::text,q.created_at::text
 from requests q left join holders by_id on by_id.id=q.user_id left join holders by_mail on q.user_id is null and by_mail.email=q.email
 order by request_key", Some(installation)).await?;
    Ok(seats.occupied)
}
