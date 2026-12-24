//! All seat consumers use the same matching rules. Write callers already
//! hold the installation and seat revision locks. Stream one statement snapshot
//! so even a large installation never needs a partial result or a row cap.
use super::{DENIED, INVALID, Result};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;
mod dao;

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
    usage(db, dao::Source::Signed).await
}

pub(crate) async fn worker(db: &mut PgConnection) -> Result<Usage> {
    usage(db, dao::Source::Worker).await
}

#[derive(Default)]
struct Seats {
    limit: Option<i64>,
    occupied: i64,
    reserved: bool,
    // Only outstanding requests need identity state. Active holders stream
    // through a counter and can arrive in any order, without a global sort.
    requests: HashMap<[u8; 16], bool>,
}
impl Seats {
    fn occupy(&mut self) -> Result<()> {
        self.occupied = self.occupied.checked_add(1).ok_or(INVALID)?;
        Ok(())
    }
    fn add(&mut self, row: PgRow) -> Result<()> {
        match row.try_get::<&str, _>("kind")? {
            "licence" if self.limit.is_none() => {
                self.limit = Some(row.try_get::<Option<i64>, _>("seat_limit")?.ok_or(DENIED)?);
            }
            "holder" => self.occupy()?,
            kind @ ("request" | "operator_request") => {
                let key =
                    luminovia_domain::identifiers::parse_uuid_bytes(row.try_get("request_key")?)
                        .map_err(|_| INVALID)?;
                let matched = self.requests.entry(key).or_default();
                // A stored user ID takes precedence over any email match.
                // A reactivation target may be inactive and absent from the
                // occupied holders, so check it independently.
                let yes = |field: &str| {
                    row.try_get::<Option<bool>, _>(field)
                        .map(|v| v == Some(true))
                };
                if row.try_get::<bool, _>("bound")? {
                    *matched |= yes("holder_id")?;
                    self.reserved |= yes("member_id")?;
                } else if kind == "operator_request" {
                    // The local operator receives only timestamps for matching
                    // holders. A request may have several matching identities.
                    if let (Some(created), Some(requested)) = (
                        row.try_get::<Option<&str>, _>("holder_created")?,
                        row.try_get::<Option<&str>, _>("requested")?,
                    ) {
                        let parse = super::super::period::stamp;
                        *matched |= parse(created)? >= parse(requested)?;
                    }
                } else {
                    *matched |= yes("holder_email")? && yes("holder_new")?;
                    self.reserved |= yes("member_email")? && yes("member_new")?;
                }
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
}

async fn usage(db: &mut PgConnection, source: dao::Source<'_>) -> Result<Usage> {
    let mut seats = Seats::default();
    dao::visit(db, source, |row| seats.add(row)).await?;
    let pending = seats
        .requests
        .into_values()
        .filter(|matched| !matched)
        .count();
    let pending = i64::try_from(pending).map_err(|_| INVALID)?;
    Ok(Usage {
        limit: seats.limit.ok_or(DENIED)?,
        occupied: seats.occupied.checked_add(pending).ok_or(INVALID)?,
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
    let seats = usage(db, dao::Source::Installation(installation)).await?;
    Ok(seats.occupied)
}
