//! Row visibility only. These intermediate joins are private to the view
//! owner, including the organisation links used to disambiguate ownership.
use super::Projection;
use sea_query::{Expr, Query};

fn scalar_uid() -> Expr {
    Expr::from(Query::select().expr(crate::commands::uid()).take())
}

#[path = "audience/blocks.rs"]
mod blocks;
#[path = "audience/customer.rs"]
mod customer;
#[path = "audience/links.rs"]
mod links;
#[path = "audience/release.rs"]
mod release;
#[path = "audience/visibility.rs"]
mod visibility;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_company_blocks", blocks::reader_company_blocks()),
    built_view!("reader_blocked_jobs", blocks::reader_blocked_jobs()),
    built_view!("reader_unblocked_jobs", blocks::reader_unblocked_jobs()),
    built_view!("reader_teacher_jobs", visibility::reader_teacher_jobs()),
    built_view!("reader_visible_jobs", visibility::reader_visible_jobs()),
    built_view!("reader_job_links", links::reader_job_links()),
    built_view!("reader_job_owners", links::reader_job_owners()),
    built_view!(
        "reader_release_inputs_v2",
        release::reader_release_inputs_v2()
    ),
    built_view!(
        "reader_release_session_times",
        release::reader_release_session_times()
    ),
    built_view!("reader_customer_jobs", customer::reader_customer_jobs()),
    built_view!("reader_customer_runs", customer::reader_customer_runs()),
];

#[cfg(test)]
mod tests {
    use super::{blocks, customer, links, release};
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn audience_graph_keeps_distinct_recursive_edges() {
        let blocked = blocks::reader_blocked_jobs().to_string(PostgresQueryBuilder);
        assert!(blocked.starts_with("WITH RECURSIVE"));
        assert_eq!(blocked.matches(" UNION ALL ").count(), 2);
        assert_eq!(blocked.matches(" UNION ").count(), 3);
        let owners = links::reader_job_owners().to_string(PostgresQueryBuilder);
        assert!(owners.contains("NOT EXISTS"));
    }

    #[test]
    fn audience_release_keeps_claim_and_licence_checks() {
        let release = release::reader_release_inputs_v2().to_string(PostgresQueryBuilder);
        assert!(release.contains("SELECT auth.uid()"));
        let runs = customer::reader_customer_runs().to_string(PostgresQueryBuilder);
        assert!(runs.contains("release_commit"));
        assert!(runs.contains("grace_until"));
        assert!(runs.contains("company_premium_settings"));
    }
}
