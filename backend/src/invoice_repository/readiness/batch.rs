//! Request-local, single-use rows for a page of already authorized runs.
//! Each query selects its run UUID as batch_id, preserving the existing
//! per-course ordering. Never share results across callers or transactions.
use super::*;

pub(super) const PAGE: usize = 32;
const CACHE_ROWS: usize = 4096;
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Source {
    Legacy(&'static str),
    Papers,
}
impl Source {
    async fn fetch(
        self,
        db: &mut PgConnection,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<PgRow>> {
        match self {
            Self::Legacy(sql) => Ok(sqlx::query(sql)
                .bind(ids)
                .bind(limit as i64)
                .fetch_all(db)
                .await?),
            Self::Papers => {
                use crate::invoice_repository::exam_papers::{Scope, dao};
                dao::rows(db, Scope::Training, ids, limit as u64).await
            }
        }
    }
}
type Groups = HashMap<String, Vec<PgRow>>;

pub(super) struct Batch<'a> {
    db: &'a mut PgConnection,
    ids: Vec<String>,
    cached: HashMap<Source, Option<Groups>>,
}

impl<'a> Batch<'a> {
    pub(super) fn single(db: &'a mut PgConnection) -> Self {
        Self {
            db,
            ids: Vec::new(),
            cached: HashMap::new(),
        }
    }

    pub(super) fn page(db: &'a mut PgConnection, runs: &[PgRow]) -> Result<Self> {
        let mut batch = Self::single(db);
        if runs.len() > 1 {
            for run in runs {
                let key: String = run.try_get("id")?;
                if batch.ids.contains(&key) {
                    return Err(INVALID);
                }
                batch.ids.push(key);
            }
        }
        Ok(batch)
    }

    pub(super) async fn rows(&mut self, sql: &'static str, key: &str) -> Result<Vec<PgRow>> {
        self.rows_with_limit(sql, key, super::super::MAX_PAYMENTS)
            .await
    }

    pub(super) async fn rows_with_limit(
        &mut self,
        sql: &'static str,
        key: &str,
        limit: usize,
    ) -> Result<Vec<PgRow>> {
        self.load(Source::Legacy(sql), key, limit).await
    }

    pub(super) async fn papers(&mut self, key: &str) -> Result<Vec<PgRow>> {
        self.load(Source::Papers, key, super::super::MAX_PAYMENTS)
            .await
    }

    async fn load(&mut self, source: Source, key: &str, limit: usize) -> Result<Vec<PgRow>> {
        if !self.ids.is_empty() {
            if !self.ids.iter().any(|id| id == key) {
                return Err(INVALID);
            }
            if !self.cached.contains_key(&source) {
                let rows = source.fetch(self.db, &self.ids, CACHE_ROWS + 1).await?;
                // Never serve a partial group. For unusually large result sets
                // keep the original limit per run, even on multi-course pages.
                let groups = if rows.len() > CACHE_ROWS {
                    None
                } else {
                    let mut groups = Groups::new();
                    for row in rows {
                        groups
                            .entry(row.try_get("batch_id")?)
                            .or_default()
                            .push(row);
                    }
                    Some(groups)
                };
                self.cached.insert(source, groups);
            }
            if let Some(Some(groups)) = self.cached.get_mut(&source) {
                let rows = groups.remove(key).unwrap_or_default();
                if rows.len() > limit {
                    return Err(ReadError::TooLarge);
                }
                return Ok(rows);
            }
        }
        let rows = source.fetch(self.db, &[key.to_owned()], limit + 1).await?;
        if rows.len() > limit {
            return Err(ReadError::TooLarge);
        }
        Ok(rows)
    }

    pub(super) async fn one(&mut self, sql: &'static str, key: &str) -> Result<Option<PgRow>> {
        let mut rows = self.rows(sql, key).await?;
        if rows.len() > 1 {
            return Err(INVALID);
        }
        Ok(rows.pop())
    }
}
