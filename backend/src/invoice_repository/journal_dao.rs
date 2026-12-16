//! Every journal route is a compile-time capability. Only the recorded
//! mutation may supply its event. Runtime and reader share the same builder.
use super::builder::statement;
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, OnConflict, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(crate) struct Journal {
    source: &'static str,
    table: &'static str,
}

macro_rules! routes {
    ($($key:ident => $source:literal,)+) => {
        $(pub(crate) const $key:Journal=Journal{source:$source,table:concat!("journal_",$source)};)+
        const ROUTES:&[Journal]=&[$($key,)+];
    }
}
routes! {
    ACCESS_FILE_AUDIT => "access_file_audit",
    ASSESS_LOCK_AUDIT => "assess_lock_audit",
    ATT_LOCK_EVENTS => "att_lock_events",
    BILLING_AUDIT => "billing_audit",
    BLOCK_LOG_EVENTS => "block_log_events",
    CALENDAR_LOG => "calendar_log",
    CASE_AUDIT => "case_audit",
    CATALOGUE_LOCK_AUDIT => "catalogue_lock_audit",
    COMMENT_MODERATE_AUDIT => "comment_moderate_audit",
    COMMERCIAL_ACTIVITY => "commercial_activity",
    CORRECT_AUDIT => "correct_audit",
    CREATE_JOB_AUDIT => "create_job_audit",
    CW_LOCK_AUDIT => "cw_lock_audit",
    DECISION_WRITE_AUDIT => "decision_write_audit",
    DISCUSSION_AUDIT => "discussion_audit",
    DISPATCH_WRITE_AUDIT => "dispatch_write_audit",
    EDIT_AUDIT => "edit_audit",
    EVALUATION_AUDIT => "evaluation_audit",
    EVIDENCE_WRITE_AUDIT => "evidence_write_audit",
    EXPENSE_WRITE_AUDIT => "expense_write_audit",
    FILING_AUDIT => "filing_audit",
    FORUM_LOG_EVENTS => "forum_log_events",
    GRADING_WRITE_AUDIT => "grading_write_audit",
    HANDOFF_WRITE_AUDIT => "handoff_write_audit",
    IMPORT_AUDIT => "import_audit",
    INTEGRATION_LOCK_AUDIT => "integration_lock_audit",
    LIFECYCLE_EVENTS => "lifecycle_events",
    MARKET_WRITE_AUDIT => "market_write_audit",
    MATERIAL_EDIT_AUDIT => "material_edit_audit",
    MATERIAL_INSPECT_AUDIT => "material_inspect_audit",
    MATERIAL_PUBLISH_AUDIT => "material_publish_audit",
    MATERIAL_RESTORE_AUDIT => "material_restore_audit",
    MATERIALS_LOCK_AUDIT => "materials_lock_audit",
    PARTICIPANT_CHANGE_AUDIT => "participant_change_audit",
    PATH_ENROL_AUDIT => "path_enrol_audit",
    PATH_WRITE_AUDIT => "path_write_audit",
    PERSONAL_WRITE_EVENTS => "personal_write_events",
    PLACEMENT_AUDIT => "placement_audit",
    PRICE_AUDIT => "price_audit",
    PROGRESS_SET_AUDIT => "progress_set_audit",
    PROPOSAL_AUDIT => "proposal_audit",
    RELEASE_WRITE_AUDIT => "release_write_audit",
    ROSTER_AUDIT => "roster_audit",
    SERIES_WRITE_AUDIT => "series_write_audit",
    START_LOCK_AUDIT => "start_lock_audit",
    SWAP_WRITE_EVENTS => "swap_write_events",
    TIMED_LOCK_AUDIT => "timed_lock_audit",
    TOPICS_WRITE_LOG => "topics_write_log",
    WS_LOCK_AUDIT => "ws_lock_audit",
}

impl Journal {
    fn build(self, action: &str, key: Option<&str>, details: String) -> WithQuery {
        const RETURNED: [&str; 5] = ["id", "actor_id", "action", "resource_id", "created_at"];
        let mut record = Query::insert();
        record
            .into_table(("private", self.table))
            .columns(["actor_id", "action", "resource_id", "details"])
            .values_panic([
                Func::cust("auth.uid").into(),
                Expr::val(action.to_owned()),
                Expr::val(key.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ])
            .returning(Query::returning().columns(RETURNED));
        let actions = Query::select()
            .column("action")
            .from(("private", "journal_actions"))
            .take();
        let receipt = Query::select()
            .columns(RETURNED)
            .expr(Expr::val(None::<String>).cast_as("text[]"))
            .from("recorded")
            .and_where(Expr::col("action").in_subquery(actions))
            .take();
        let mut event = Query::insert();
        event
            .into_table(("private", "journal_event"))
            .columns(RETURNED.into_iter().chain(["changed_fields"]))
            .select_from(receipt)
            .expect("one field per journal column")
            .on_conflict(OnConflict::new().do_nothing().to_owned());
        let mut recorded = CommonTableExpression::new();
        recorded.table_name("recorded").query(record);
        let mut logged = CommonTableExpression::new();
        logged.table_name("receipt").query(event);
        let mut command = WithQuery::new();
        command.cte(recorded).cte(logged).query(
            Query::select()
                .expr(Expr::val(1_i32))
                .from("recorded")
                .take(),
        );
        command
    }

    pub(crate) async fn record(
        self,
        db: &mut PgConnection,
        action: impl AsRef<str>,
        key: impl AsRef<str>,
        details: &serde_json::Value,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        self.record_optional(db, action.as_ref(), Some(key.as_ref()), details)
            .await
    }
    pub(crate) async fn record_optional(
        self,
        db: &mut PgConnection,
        action: &str,
        key: Option<&str>,
        details: &serde_json::Value,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        let (sql, args) = statement(&self.build(action, key, details.to_string()));
        sqlx::query_with(sql, args).execute(db).await
    }
}

pub(crate) fn signatures() -> impl Iterator<Item = (&'static str, &'static str)> {
    static STATEMENTS: LazyLock<Vec<(&str, String)>> = LazyLock::new(|| {
        ROUTES
            .iter()
            .map(|route| {
                let (sql, _) = statement(&route.build("", None, "{}".into()));
                (route.source, sql.0)
            })
            .collect()
    });
    STATEMENTS.iter().map(|(name, sql)| (*name, sql.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bound_values_change_for_each_installed_route() {
        assert_eq!(ROUTES.len(), signatures().count());
        for (route, (source, expected)) in ROUTES.iter().zip(signatures()) {
            let (sql, _) = statement(&route.build(
                "secret-action",
                Some("secret-id"),
                "secret-payload".into(),
            ));
            assert_eq!(source, route.source);
            assert_eq!(sql.0, expected);
            assert!(!expected.contains("secret-"));
            assert!(expected.contains(route.table));
            assert!(expected.contains("journal_actions"));
            assert!(expected.contains("journal_event"));
        }
    }
}
