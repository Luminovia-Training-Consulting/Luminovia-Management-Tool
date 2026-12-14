//! All seat consumers use the same matching rules. Write callers already
//! hold the installation and seat revision locks. Use one cursor snapshot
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
    sqlx::query(
        "declare academy_seats no scroll cursor for select kind,seat_limit,token::text as request_key,
        bound,holder_id,holder_email,holder_new,member_id,member_email,member_new
        from private.academy_seat_facts order by token",
    )
    .persistent(false)
    .execute(&mut *db)
    .await?;
    usage(db).await
}

pub(crate) async fn worker(db: &mut PgConnection) -> Result<Usage> {
    sqlx::query(
        "declare academy_seats no scroll cursor for select kind,seat_limit,token::text as request_key,
        bound,holder_id,holder_email,holder_new,member_id,member_email,member_new
        from private.identity_seat_facts order by token",
    )
    .persistent(false)
    .execute(&mut *db)
    .await?;
    usage(db).await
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
            "request" => {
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

async fn usage(db: &mut PgConnection) -> Result<Usage> {
    let mut seats = Seats::default();
    loop {
        let rows = sqlx::query("fetch forward 1024 from academy_seats")
            .persistent(false)
            .fetch_all(&mut *db)
            .await?;
        let last = rows.len() < 1024;
        for row in rows {
            seats.add(row)?;
        }
        if last {
            break;
        }
    }
    sqlx::query("close academy_seats")
        .persistent(false)
        .execute(db)
        .await?;
    seats.finish_request()?;
    Ok(Usage {
        limit: seats.limit.ok_or(DENIED)?,
        occupied: seats.occupied,
        reserved: seats.reserved,
    })
}
