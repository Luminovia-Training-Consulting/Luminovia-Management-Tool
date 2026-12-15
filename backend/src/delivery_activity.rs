//! The worker supplies final event IDs and times. Only a successful state
//! transition can write a corresponding journal entry in this statement.
pub(crate) const EXPIRED: &str =
    "with changed as (update private.relay_push set state='uncertain',lease_until=null,error_code='lease_expired',finished_at=$2::text::timestamptz
       where id=any($1::text[]::uuid[]) and state='sending' returning id), recorded as (
       insert into private.relay_delivery_events(id,action,resource_id,created_at)
       select e.event_id::uuid,'push.delivery_uncertain',c.id,$2::text::timestamptz
       from changed c join unnest($1::text[],$3::text[]) e(resource,event_id) on e.resource::uuid=c.id
       on conflict(id) do nothing) select 1 from changed";
pub(crate) const SUPPRESSED: &str =
    "with changed as (update private.relay_push set state='suppressed',finished_at=$1::text::timestamptz,lease_until=null where state='leased' returning id), recorded as (
       insert into private.relay_delivery_events(id,action,resource_id,created_at)
       select $2::text::uuid,'push.delivery_suppressed',id,$1::text::timestamptz from changed
       on conflict(id) do nothing) select 1 from changed";
pub(crate) const FINISHED: &str =
    "with changed as (update private.relay_push set state=$1,available_at=coalesce($2::text::timestamptz,available_at),lease_until=null,last_outcome=$3,error_code=$4,finished_at=$5::text::timestamptz where state='sending' returning id), recorded as (
       insert into private.relay_delivery_events(id,action,resource_id,created_at)
       select $6::text::uuid,$7,id,$5::text::timestamptz from changed where $6::text is not null
       on conflict(id) do nothing) select 1 from changed";
pub(crate) const WEBHOOK: &str =
    "with changed as (update private.webhook_queue set state=$3,lease_token=null,available_at=$4::text::timestamptz
       where id=$1::text::uuid and lease_token=$2::text::uuid and state='pending' and available_at>statement_timestamp() returning id), recorded as (
       insert into private.webhook_delivery_events(id,action,resource_id,created_at)
       select $5::text::uuid,$6,id,$7::text::timestamptz from changed where $5::text is not null
       on conflict(id) do nothing) select 1 from changed";
