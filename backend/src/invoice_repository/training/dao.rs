//! Permission-scoped inputs for the training control center. Reuse the
//! caller's snapshot for the actor, invoices and subsequent ledger reads.
use super::super::period::bounded_rows;
use super::{Context, PgConnection, ReadError};
use sqlx::Row;

pub(super) struct Actor {
    pub zone: String,
    pub gross: bool,
    pub courses: bool,
    pub capacity: bool,
}

pub(super) struct Invoice<'a> {
    pub id: &'a str,
    pub number: &'a str,
    pub amount: &'a str,
    pub currency: &'a str,
    pub due: Option<&'a str>,
    pub organisation: &'a str,
    pub name: &'a str,
}

pub(super) struct TrainingDao<'a>(pub &'a mut PgConnection);

impl TrainingDao<'_> {
    pub async fn actor(&mut self) -> Result<Actor, ReadError> {
        let (zone, gross, courses, capacity) =
            sqlx::query_as("select time_zone,gross,courses,capacity from private.training_actor")
                .fetch_optional(&mut *self.0)
                .await?
                .ok_or(ReadError::Denied)?;
        Ok(Actor {
            zone,
            gross,
            courses,
            capacity,
        })
    }

    pub async fn invoices(
        &mut self,
        ctx: &Context,
        mut visit: impl FnMut(Invoice<'_>) -> Result<(), ReadError>,
    ) -> Result<(), ReadError> {
        let query = sqlx::query(
            "select id::text, number, total_amount::text, currency, due_on::text, organisation_id::text, name
             from private.training_receivables
             where issued_on >= $1::text::date and issued_on < $2::text::date
             order by due_on, id limit $3"
        ).bind(ctx.range.from.to_string()).bind(ctx.range.until.to_string());
        bounded_rows(self.0, query, |r| {
            visit(Invoice {
                id: r.try_get("id")?,
                number: r.try_get("number")?,
                amount: r.try_get("total_amount")?,
                currency: r.try_get("currency")?,
                due: r.try_get("due_on")?,
                organisation: r.try_get("organisation_id")?,
                name: r.try_get("name")?,
            })
        })
        .await
    }
}
