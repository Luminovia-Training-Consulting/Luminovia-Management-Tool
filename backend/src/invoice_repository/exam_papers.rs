//! Resolve paper availability once per document, independent of row order.
//! Supersession happens before checking scan results or removal status.
use super::{MAX_PAYMENTS, ReadError, period::bounded};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;

macro_rules! papers {
    ($view:literal) => {
        concat!(
            "select run_id::text,run_id::text batch_id,document_id::text,revision,removed,deleted,
        scan_status,hashed,media_type from ",
            $view,
            " where run_id=any($1::text[]::uuid[]) limit $2"
        )
    };
}
pub(super) const TRAINING: &str = papers!("private.training_paper_versions");
pub(super) const STATE: &str = papers!("private.timed_student_versions");
pub(super) const SUBMISSION: &str = papers!("private.assessment_paper_versions");
const ALERT: &str = papers!("portal_alerts.training_paper_versions");
// Keep the manager's settings and every candidate in one snapshot under
// the course lock. The left join preserves authorized runs with no paper.
pub(super) const TIMED: &str = "select r.id::text run_id,r.written,r.timed,r.required,
 p.document_id::text,p.revision,p.removed,p.deleted,p.scan_status,p.hashed,p.media_type
 from private.timed_preparation_v2 r left join private.timed_paper_versions p on p.run_id=r.id
 where r.id=$1::text::uuid limit $2";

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
    let rows = bounded(
        sqlx::query(
            "select run_id::text,document_id::text,paper_id::text,revision,removed,deleted,
        scan_status,hashed,media_type from private.learning_worker_paper_versions limit $1",
        )
        .bind(MAX_PAYMENTS as i64 + 1)
        .fetch_all(db)
        .await?,
    )?;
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
        let source = match self {
            Self::Alert => ALERT,
            Self::Student => STATE,
            Self::Submission => SUBMISSION,
        };
        let rows = bounded(
            sqlx::query(source)
                .bind(&[run][..])
                .bind(MAX_PAYMENTS as i64 + 1)
                .fetch_all(db)
                .await?,
        )?;
        available(rows, run)
    }
}
pub(super) fn prepared(row: &PgRow, paper: bool) -> Result<bool, ReadError> {
    Ok(row.try_get::<bool, _>("written")?
        || row.try_get::<Option<bool>, _>("required")?.unwrap_or(true)
            && (row.try_get::<bool, _>("timed")? || paper))
}
pub(super) async fn timed(db: &mut PgConnection, run: &str) -> Result<bool, ReadError> {
    let rows = bounded(
        sqlx::query(TIMED)
            .bind(run)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(db)
            .await?,
    )?;
    let first = rows.first().ok_or(ReadError::Denied)?;
    let mut papers = Papers::default();
    for row in &rows {
        if row.try_get::<Option<&str>, _>("document_id")?.is_some() {
            papers.observe(row)?;
        }
    }
    prepared(first, papers.ready_runs().any(|id| id == run))
}
