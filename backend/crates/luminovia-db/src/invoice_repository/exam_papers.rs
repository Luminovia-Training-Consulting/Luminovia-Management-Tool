//! Resolve paper availability once per document, independent of row order.
//! Supersession happens before checking scan results or removal status.
use super::{MAX_PAYMENTS, ReadError, period::bounded};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;

pub(super) mod dao;
#[derive(Default)]
pub(super) struct Papers<T = ()>(HashMap<(String, String), (i64, Option<T>)>);
impl Papers {
    pub(super) fn observe(&mut self, row: &PgRow) -> Result<(), ReadError> {
        self.observe_reference(row, ())
    }
    pub(super) fn ready_runs(self) -> impl Iterator<Item = String> {
        self.0
            .into_iter()
            .filter_map(|((run, _), (_, valid))| valid.map(|_| run))
    }
}
impl<T: Ord> Papers<T> {
    fn observe_reference(&mut self, row: &PgRow, reference: T) -> Result<(), ReadError> {
        let key = (row.try_get("run_id")?, row.try_get("document_id")?);
        let revision: i64 = row.try_get("revision")?;
        let current = self.0.entry(key).or_insert((revision, None));
        if revision < current.0 {
            return Ok(());
        }
        let valid = !row.try_get::<bool, _>("removed")?
            && !row.try_get::<bool, _>("deleted")?
            && row.try_get::<Option<&str>, _>("scan_status")? == Some("clean")
            && row.try_get::<bool, _>("hashed")?
            && row.try_get::<Option<&str>, _>("media_type")? == Some("application/pdf");
        // Multiple references to the same revision qualify if any is live.
        if revision > current.0 {
            *current = (revision, None);
        }
        if valid && current.1.as_ref().is_none_or(|old| reference < *old) {
            current.1 = Some(reference);
        }
        Ok(())
    }
}

/// The service projection is scoped to one locked submission. Pin a stable
/// link so the scanner cannot silently switch papers during a write.
pub(super) async fn scan_reference(db: &mut PgConnection) -> Result<String, ReadError> {
    let rows = dao::worker(db).await?;
    let mut papers = Papers::<String>::default();
    for row in &rows {
        papers.observe_reference(row, row.try_get("paper_id")?)?;
    }
    papers
        .0
        .into_values()
        .filter_map(|(_, link)| link)
        .min()
        .ok_or(ReadError::Denied)
}

pub(super) fn available(rows: Vec<PgRow>, run: &str) -> Result<bool, ReadError> {
    let mut papers = Papers::default();
    for row in rows {
        papers.observe(&row)?;
    }
    Ok(papers.ready_runs().any(|id| id == run))
}
pub(super) enum Scope {
    Training,
    Alert,
    Student,
    Submission,
}
impl Scope {
    pub(super) async fn available(
        self,
        db: &mut PgConnection,
        run: &str,
    ) -> Result<bool, ReadError> {
        let rows = bounded(dao::rows(db, self, &[run], MAX_PAYMENTS as u64 + 1).await?)?;
        available(rows, run)
    }
}
pub(super) fn prepared(row: &PgRow, paper: bool) -> Result<bool, ReadError> {
    Ok(row.try_get::<bool, _>("written")?
        || row.try_get::<Option<bool>, _>("required")?.unwrap_or(true)
            && (row.try_get::<bool, _>("timed")? || paper))
}
pub(super) async fn timed(db: &mut PgConnection, run: &str) -> Result<bool, ReadError> {
    let rows = dao::timed(db, run).await?;
    let first = rows.first().ok_or(ReadError::Denied)?;
    let mut papers = Papers::default();
    for row in &rows {
        if row.try_get::<Option<&str>, _>("document_id")?.is_some() {
            papers.observe(row)?;
        }
    }
    prepared(first, papers.ready_runs().any(|id| id == run))
}
