//! Source states are locked by the corresponding worker operations. A retry
//! that remains pending returns its normal row count without writing an event.
macro_rules! transition {
    ($update:literal, $destination:literal, $prefix:literal, $states:literal) => {
        concat!(
            "with changed as (",
            $update,
            " returning id,state), recorded as (",
            "insert into private.",
            $destination,
            "(id,action,resource_id,created_at) ",
            "select gen_random_uuid(),'",
            $prefix,
            "'||state,id,clock_timestamp() ",
            "from changed where state in (",
            $states,
            ") on conflict(id) do nothing) ",
            "select 1 from changed"
        )
    };
}
macro_rules! push {
    ($update:literal) => {
        transition!(
            $update,
            "relay_delivery_events",
            "push.delivery_",
            "'accepted','failed','suppressed','uncertain'"
        )
    };
}
pub(crate) const EXPIRED: &str = push!(
    "update private.relay_push set state='uncertain',lease_until=null,error_code='lease_expired',finished_at=now() where id=any($1::text[]::uuid[]) and state='sending'"
);
pub(crate) const SUPPRESSED: &str = push!(
    "update private.relay_push set state='suppressed',finished_at=now(),lease_until=null where state='leased'"
);
pub(crate) const FINISHED: &str = push!(
    "update private.relay_push set state=$1,available_at=coalesce($2::text::timestamptz,available_at),lease_until=null,last_outcome=$3,error_code=$4,finished_at=$5::text::timestamptz where state='sending'"
);
pub(crate) const WEBHOOK: &str = transition!(
    "update private.webhook_queue set state=$3,lease_token=null,available_at=$4::text::timestamptz
         where id=$1::text::uuid and lease_token=$2::text::uuid and state='pending' and available_at>statement_timestamp()",
    "webhook_delivery_events", "webhook.delivery_", "'delivered','failed','cancelled'"
);
