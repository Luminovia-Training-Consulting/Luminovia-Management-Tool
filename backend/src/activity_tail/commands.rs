// A single command can own both the general business journal and an
// additional status transition. Each write emits both events atomically,
// preserving the original row count and source RETURNING projection.
macro_rules! transition_create {
    ($kind:literal,$query:literal,$key:literal,$action:literal) => {
        concat!(
            "with changed as (",
            $query,
            " returning ",
            $key,
            " as target), notified as (",
            "insert into private.command_transitions(actor_id,action,resource_id) ",
            "select auth.uid(),'",
            $action,
            "',target from changed) ",
            event!($kind, "created", "target", "")
        )
    };
}
macro_rules! confirmed {
    ($query:literal) => {
        concat!(
            "with changed as (",
            $query,
            "), notified as (",
            "insert into private.command_transitions(actor_id,action,resource_id) ",
            "select auth.uid(),'claim.confirmed',id::uuid from changed), recorded as (",
            event!("job_claims", "created", "id::uuid", ""),
            ") select id from changed"
        )
    };
}
macro_rules! contact_change {
    ($kind:literal,$query:literal,$view:literal,$pk:literal,$action:literal,$result:literal,$condition:literal) => {
        concat!(
            "with changed as (",
            $query,
            "), difference as (select c.",
            $pk,
            " from changed c ",
            "join private.",
            $view,
            " previous using(",
            $pk,
            ") where c.contact_id is distinct from previous.contact_id), ",
            "notified as (insert into private.command_transitions(actor_id,action,resource_id) ",
            "select auth.uid(),'",
            $action,
            "',",
            $pk,
            " from difference), recorded as (",
            event!($kind, "updated", $pk, $condition),
            ") select ",
            $result,
            " from changed"
        )
    };
}
