//! Presentation and paging for already scoped support and announcement rows.
//! Search-only descriptions and unpublished text never enter list responses.
use super::*;
use crate::invoice_repository::text_case::Case;
use sqlx::postgres::PgRow;

pub(super) fn at(row: &PgRow, field: &str) -> Result<Option<String>> {
    row.try_get::<Option<&str>, _>(field)?
        .map(instant)
        .transpose()
}

// The two fixed projections let the default inbox skip large message bodies.
macro_rules! projection {
    ($pager:expr,$fields:literal,$extra:literal,$source:literal) => {
        if $pager.searching() {
            concat!("select ", $fields, ",", $extra, " ", $source)
        } else {
            concat!("select ", $fields, " ", $source)
        }
    };
}
pub(super) use projection;

pub(super) struct Page {
    pub(super) cursor: Cursor,
    column: &'static str,
    needle: String,
    policy: Case,
    items: Vec<Value>,
}
impl Page {
    pub(super) async fn new(
        db: &mut PgConnection,
        cursor: Cursor,
        column: &'static str,
        term: &str,
    ) -> Result<Self> {
        let policy = if term.is_empty() {
            Case::Ascii
        } else {
            Case::load(db).await?
        };
        Ok(Self {
            cursor,
            column,
            needle: policy.lower(term),
            policy,
            items: Vec::new(),
        })
    }
    pub(super) fn searching(&self) -> bool {
        !self.needle.is_empty()
    }
    pub(super) fn batch(&self) -> i64 {
        if self.searching() {
            128
        } else {
            self.cursor.limit + 1
        }
    }

    /// Read ahead on the same repeatable-read snapshot. The internal scan
    /// advances past misses, but the public cursor uses the final returned hit.
    pub(super) fn complete(
        &mut self,
        rows: Vec<PgRow>,
        fields: &[&str],
        present: fn(&PgRow) -> Result<Value>,
    ) -> Result<bool> {
        for row in &rows {
            if self.searching() {
                let mut text = String::new();
                for (i, key) in fields.iter().enumerate() {
                    if i != 0 {
                        text.push(' ');
                    }
                    text.push_str(row.try_get::<Option<&str>, _>(*key)?.unwrap_or_default());
                }
                if !self.policy.lower(&text).contains(&self.needle) {
                    continue;
                }
            }
            self.items.push(present(row)?);
            if self.items.len() > self.cursor.limit as usize {
                return Ok(true);
            }
        }
        if rows.len() < self.batch() as usize {
            return Ok(true);
        }
        let last = rows.last().ok_or(INVALID)?;
        self.cursor.at = Some(instant(last.try_get(self.column)?)?);
        self.cursor.key = Some(last.try_get("id")?);
        Ok(false)
    }
    pub(super) fn finish(self) -> Value {
        page(self.items, self.cursor.limit, self.column)
    }
}
