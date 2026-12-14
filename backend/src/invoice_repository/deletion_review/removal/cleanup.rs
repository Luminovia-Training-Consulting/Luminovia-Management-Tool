//! Fold the former job and receipt cleanup into the reviewed rows. The only
//! writer for those identities is apply's ordinary permit-bound delete queue.
use super::*;

const JOBS: &str = "public.jobs";
const RECEIPTS: &str = "private.customer_order_receipts";
const NOTICES: &str = "public.notifications";

pub(in crate::invoice_repository::deletion_review) struct Cleanup {
    jobs: Vec<String>,
    receipts: Vec<String>,
    notices: Vec<String>,
}

async fn keys(db: &mut PgConnection, s: &Scope, table: &str, key: &str) -> Result<Vec<String>> {
    let Some(filter) = s.selector(table) else {
        return Ok(Vec::new());
    };
    let sql =
        format!("select x.{key}::text from {table} x where {filter} order by x.{key} limit 50001");
    checked(
        sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
            .persistent(false)
            .fetch_all(db)
            .await?,
    )?
    .iter()
    .map(|id| uuid(id))
    .collect()
}

impl Cleanup {
    async fn capture(db: &mut PgConnection, s: &Scope) -> Result<Self> {
        let jobs = keys(db, s, JOBS, "id").await?;
        let receipts = keys(db, s, RECEIPTS, "notification_id").await?;
        let mut notices = receipts.iter().cloned().collect::<BTreeSet<_>>();
        if !jobs.is_empty() {
            let rows = checked(
                sqlx::query_as::<_, (String, String)>(
                    "select id::text,kind::text from public.notifications
                 where resource_id=any($1::text[]::uuid[]) limit 50001",
                )
                .bind(&jobs)
                .fetch_all(&mut *db)
                .await?,
            )?;
            for (id, kind) in rows {
                if matches!(
                    kind.as_str(),
                    "job_matching" | "job_reopened" | "course_offer_published"
                ) {
                    notices.insert(uuid(&id)?);
                }
            }
        }
        Ok(Self {
            jobs,
            receipts,
            notices: checked(notices.into_iter().collect())?,
        })
    }

    // Keep old plans usable only when they already contain every effect.
    // New membership in an outbox also requires its own row/state digest.
    async fn uncovered(
        &self,
        db: &mut PgConnection,
        scope: &Scope,
    ) -> Result<Vec<(&'static str, &'static str)>> {
        let mut missing = Vec::new();
        if self.notices.is_empty() {
            return Ok(missing);
        }
        for (table, key) in [
            (NOTICES, "id"),
            ("private.notification_email_outbox", "notification_id"),
            ("private.notification_push_outbox", "notification_id"),
        ] {
            let selected = scope.selector(table).unwrap_or_else(|| "false".into());
            let sql = format!(
                "select 1 from {table} x where x.{key}=any($1::text[]::uuid[])
                                and ({selected}) is not true limit 1"
            );
            if sqlx::query(AssertSqlSafe(sql))
                .persistent(false)
                .bind(&self.notices)
                .fetch_optional(&mut *db)
                .await?
                .is_some()
            {
                missing.push((table, key));
            }
        }
        Ok(missing)
    }

    pub(in crate::invoice_repository::deletion_review) async fn include(
        db: &mut PgConnection,
        scope: &mut Scope,
    ) -> Result<()> {
        let cleanup = Self::capture(db, scope).await?;
        let missing = cleanup.uncovered(db, scope).await?;
        if !missing.is_empty() {
            // All values were read as UUIDs and validated above. No plan or
            // caller-supplied predicate is evaluated.
            let ids = cleanup.notices.join(",");
            for (table, key) in missing {
                scope.add(table, format!("x.{key}=any('{{{ids}}}'::uuid[])"));
            }
            scope.merge();
        }
        Ok(())
    }

    pub(super) async fn begin(
        db: &mut PgConnection,
        scope: &Scope,
        op: &Operation,
        p: &Permit<'_>,
    ) -> Result<Self> {
        let cleanup = Self::capture(db, scope).await?;
        let expected = &op.expected.as_ref().ok_or(CHANGED)?["counts"];
        for (table, count) in [
            (JOBS, cleanup.jobs.len()),
            (RECEIPTS, cleanup.receipts.len()),
        ] {
            if scope.selector(table).is_some() && expected[table].as_u64() != Some(count as u64) {
                return Err(CHANGED);
            }
        }
        if !cleanup.uncovered(db, scope).await?.is_empty() {
            return Err(CHANGED);
        }
        if !cleanup.jobs.is_empty() || !cleanup.receipts.is_empty() {
            preflight::permit(db, p).await?;
            sqlx::query(
                "select set_config('luminovia.cleanup_jobs',$1,true),
                        set_config('luminovia.cleanup_receipts',$2,true),
                        set_config('luminovia.removal_cleanup',$3,true)",
            )
            .bind(cleanup.jobs.join(","))
            .bind(cleanup.receipts.join(","))
            .bind(format!("apply:{}:{}", p.operation_id(), p.permit()))
            .execute(db)
            .await?;
        }
        Ok(cleanup)
    }

    pub(super) async fn finish(self, db: &mut PgConnection) -> Result<()> {
        if self.jobs.is_empty() && self.receipts.is_empty() {
            return Ok(());
        }
        sqlx::query("select set_config('luminovia.removal_cleanup','',true),
            set_config('luminovia.cleanup_jobs','',true),set_config('luminovia.cleanup_receipts','',true)")
            .execute(&mut *db).await?;
        if sqlx::query(
            "select 1 from public.notifications where id=any($1::text[]::uuid[]) limit 1",
        )
        .bind(self.notices)
        .fetch_optional(db)
        .await?
        .is_some()
        {
            return Err(CHANGED);
        }
        Ok(())
    }
}

// Clear the full graph and every outstanding preview for this one kind and
// target. Only the operation owner can issue this transition, even when an
// obsolete preview was originally issued to a different actor.
pub(super) async fn complete(db: &mut PgConnection, op: &Operation, p: &Permit<'_>) -> Result<()> {
    if !op.applied || op.result.operation_id != p.operation_id() || op.expected.is_none() {
        return Err(CHANGED);
    }
    let plan = uuid(&op.plan)?;
    preflight::permit(db, p).await?;
    sqlx::query("select set_config('private.deletion_operation',$1,true),
        set_config('private.deletion_permit',$2,true),set_config('luminovia.removal_cleanup',$3,true)")
        .bind(p.operation_id()).bind(p.permit()).bind(format!("complete:{}:{}",p.operation_id(),p.permit()))
        .execute(&mut *db).await?;
    let changed = sqlx::query(
        "update private.removal_completion set status='completed',completed_at=$5::text::timestamptz,
          objects='[]'::jsonb,scope='[]'::jsonb
         where id=$1::text::uuid and actor_id=auth.uid() and plan_id=$2::text::uuid
         and kind=$3 and target_id=$4::text::uuid and applied and status in ('pending','failed')",
    )
    .bind(p.operation_id())
    .bind(&plan)
    .bind(&op.result.kind)
    .bind(&op.result.id)
    .bind(jiff::Timestamp::now().to_string()).execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(CHANGED);
    }
    // A missing source plan indicates an unexpected side effect. The transaction
    // must roll back even if the resulting table would otherwise look empty.
    let removed = sqlx::query(
        "delete from private.removal_plans where kind=$1 and target_id=$2::text::uuid
         and id=$3::text::uuid and actor_id=auth.uid()",
    )
    .bind(&op.result.kind)
    .bind(&op.result.id)
    .bind(&plan)
    .execute(&mut *db)
    .await?;
    if removed.rows_affected() != 1 {
        return Err(CHANGED);
    }
    sqlx::query("delete from private.removal_plans where kind=$1 and target_id=$2::text::uuid")
        .bind(&op.result.kind)
        .bind(&op.result.id)
        .execute(&mut *db)
        .await?;
    if sqlx::query(
        "select 1 from private.deletion_plans where kind=$1 and target_id=$2::text::uuid limit 1",
    )
    .bind(&op.result.kind)
    .bind(&op.result.id)
    .fetch_optional(&mut *db)
    .await?
    .is_some()
    {
        return Err(CHANGED);
    }
    preflight::permit(db, p).await?;
    sqlx::query("select set_config('luminovia.removal_cleanup','',true),
        set_config('private.deletion_operation','',true),set_config('private.deletion_permit','',true)")
        .execute(db).await?;
    Ok(())
}
