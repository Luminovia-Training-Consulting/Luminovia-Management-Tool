//! One ranking rule for grade previews, publication and competency evidence.
//! The caller sets the subject and takes the route-specific locks. Each
//! projection independently limits reads to the current published version.
use super::*;
use crate::invoice_repository::period::stamp;
use std::cmp::Reverse;

pub(in crate::invoice_repository) type Recency = (jiff::Timestamp, Reverse<[u8; 16]>);
type Rank = (i32, Recency);

pub(in crate::invoice_repository) fn recency(row: &PgRow) -> Result<Recency> {
    Ok((
        stamp(row.try_get("created_at")?)?,
        Reverse(parse_uuid_bytes(row.try_get("id")?).map_err(|_| INVALID)?),
    ))
}

#[derive(Default)]
pub(super) struct Best(Option<(Rank, PgRow)>);

impl Best {
    pub(super) fn consider(&mut self, row: PgRow) -> Result<()> {
        // Higher score, then newer submission, then smaller UUID.
        let rank = (int(&row, "score")?, recency(&row)?);
        if self.0.as_ref().is_none_or(|(current, _)| rank > *current) {
            self.0 = Some((rank, row));
        }
        Ok(())
    }

    pub(super) fn winner(self) -> Option<PgRow> {
        self.0.map(|(_, row)| row)
    }
}

pub(in crate::invoice_repository) enum Source {
    Publication,
    Competency,
}

impl Source {
    pub(in crate::invoice_repository) async fn best(
        self,
        db: &mut PgConnection,
    ) -> Result<Option<PgRow>> {
        let query = match self {
            Self::Publication => sqlx::query(
                "select id::text,quiz_version,score,passed,created_at::text from private.ws_grade_attempts",
            ),
            Self::Competency => {
                sqlx::query("select id::text,score,created_at::text from private.paths_quiz")
            }
        };
        // New quizzes permit at most ten attempts. Stream older data too,
        // retaining just the winner and never truncating before ranking.
        let mut rows = query.fetch(db);
        let mut best = Best::default();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            best.consider(row?)?;
        }
        Ok(best.winner())
    }
}

// Do not depend on storage order for historical band configurations.
pub(in crate::invoice_repository) fn label(bands: &Value, score: i32) -> Result<Option<&str>> {
    let mut selected = None;
    for band in array(bands)? {
        let threshold = band["minimum"].as_i64().ok_or(INVALID)?;
        if threshold <= i64::from(score) && selected.is_none_or(|(min, _)| threshold > min) {
            selected = Some((threshold, band["label"].as_str().ok_or(INVALID)?));
        }
    }
    Ok(selected.map(|(_, name)| name))
}
