//! Materialize validated plan changes in the caller's transaction.
use super::{PgConnection, ReadError, Result};

#[derive(Default)]
pub(super) struct Changes<'a> {
    pub resets: Vec<&'a str>,
    pub inserts: Vec<(&'a str, String)>,
    pub updates: Vec<(&'a str, String)>,
}

impl Changes<'_> {
    pub async fn save(
        self,
        db: &mut PgConnection,
        id: &str,
        expected: i32,
        next_revision: i32,
        defaults: String,
        enabled: bool,
    ) -> Result<()> {
        let Self {
            resets,
            inserts,
            updates,
        } = self;
        let changed = if expected == 0 {
            sqlx::query("insert into private.write_delivery_plan(course_run_id,defaults,overrides_enabled) values($1::text::uuid,$2::text::jsonb,$3)")
            .bind(id).bind(defaults).bind(enabled).execute(&mut *db).await?
        } else {
            sqlx::query("update private.write_delivery_plan set defaults=$2::text::jsonb,overrides_enabled=$3,revision=$4
            where course_run_id=$1::text::uuid and revision=$5")
            .bind(id).bind(defaults).bind(enabled)
            .bind(next_revision).bind(expected).execute(&mut *db).await?
        };
        if changed.rows_affected() != 1 {
            return Err(ReadError::Conflict);
        }
        if !resets.is_empty() {
            sqlx::query("delete from private.write_delivery_override where course_session_id=any($1::text[]::uuid[])")
            .bind(resets).execute(&mut *db).await?;
        }
        const INSERT: &str = "insert into private.write_delivery_override(course_session_id,config)
            select id::uuid,body::jsonb from unnest($1::text[],$2::text[]) as x(id,body)";
        const UPDATE: &str = "update private.write_delivery_override set config=x.body::jsonb
            from unnest($1::text[],$2::text[]) as x(id,body) where course_session_id=x.id::uuid";
        for (rows, statement) in [(inserts, INSERT), (updates, UPDATE)] {
            if rows.is_empty() {
                continue;
            }
            let n = rows.len();
            let (keys, contents): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
            let saved = sqlx::query(statement)
                .bind(keys)
                .bind(contents)
                .execute(&mut *db)
                .await?;
            if saved.rows_affected() != n as u64 {
                return Err(ReadError::Conflict);
            }
        }
        Ok(())
    }
}
