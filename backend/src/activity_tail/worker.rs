//! Fixed worker statements. A transition and its journal entry commit or
//! roll back together. Locked source rows provide the prior state, and
//! pre-existing views retain ownership, lease and installation checks.
macro_rules! identity {
    ($q:literal,$action:literal,$filter:literal) => {
        concat!(
            "with changed as (",
            $q,
            " returning id,actor_id,mode), recorded as (",
            "insert into private.identity_transitions(actor_id,action,resource_id) ",
            "select actor_id,'",
            $action,
            "',id from changed where ",
            $filter,
            ") select 1 from changed"
        )
    };
}
pub const CREATE_FAILED:&str="with changed as (update private.identity_creation set status='failed' where status='reserved' returning id,actor_id)
 insert into private.identity_transitions(actor_id,action,resource_id)
 select actor_id,'account.creation_failed',id from changed";
pub const RESERVE:&str="with changed as (insert into private.identity_reserve(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id)
 select installation_id,actor,request_id,mail,$1,'participant',org,'invite',true,true,course from private.identity_scope where op='reserve'
 on conflict do nothing returning id), recorded as (
 insert into private.identity_transitions(actor_id,action,resource_id)
 select s.actor,'account.invitation.reserved',c.id from changed c cross join private.identity_scope s where s.op='reserve') select id::text from changed";
pub const FAILED: &str = identity!(
    "update private.identity_academy set status='failed' where status in('reserved','cleanup')",
    "account.invitation.failed",
    "mode='invite'"
);
pub const REJECTED: &str = identity!(
    "update private.identity_academy set status='failed',delivery_rejected=true where status='reserved' and user_id is null",
    "account.invitation.failed",
    "mode='invite'"
);
pub const CREATED: &str = identity!(
    "update private.identity_academy set status='created',user_id=$1::text::uuid where status='reserved'",
    "account.invitation.sent",
    "mode='invite'"
);
pub const INVITED:&str="with changed as (update private.identity_invitation set status=$1,auth_user_id=$2::text::uuid,completed_at=now(),delivery_rejected=$3 where status='reserved' returning actor_id,id,delivery_rejected),
 recorded as (insert into private.identity_transitions(actor_id,action,resource_id)
 select c.actor_id,'invitation.delivery_rejected',c.id from changed c join private.identity_invitation previous using(id)
 where c.delivery_rejected and not previous.delivery_rejected) select 1 from changed";
pub const DISPATCH:&str="with changed as (update private.identity_dispatch set status=$1 where status='pending' returning id,status), recorded as (
 insert into private.identity_transitions(actor_id,action,resource_id)
 select actor_id,'account.invitation.failed',id from changed join private.identity_dispatch_origin using(id) where status='failed') select 1 from changed";
pub const DELIVERED:&str="with changed as (update private.identity_dispatch set status=$1 where status='sending' returning id,status),
 recorded as (insert into private.identity_transitions(actor_id,action,resource_id)
 select actor_id,'account.invitation.'||status,id from changed join private.identity_dispatch_origin using(id) where status in ('sent','failed')) select 1 from changed";

macro_rules! email {
    ($q:literal, $action:literal) => {
        concat!(
            "with changed as (",
            $q,
            " returning id), recorded as (",
            "insert into private.relay_transitions(action,resource_id) ",
            "select ",
            $action,
            ",id from changed where ",
            $action,
            " is not null) ",
            "select 1 from changed"
        )
    };
}
pub const EXPIRED: &str = email!(
    "update private.relay_email set state='uncertain',lease_until=null,error_code='send_lease_expired',finished_at=$2::text::timestamptz,available_at=$2::text::timestamptz where id=any($1::text[]::uuid[]) and state='sending'",
    "'mail.delivery_uncertain'::text"
);
pub const SUPPRESSED: &str = email!(
    "update private.relay_email set state='suppressed',finished_at=$1::text::timestamptz,lease_until=null,error_code='recipient_or_preferences_changed' where state='leased'",
    "'mail.delivery_suppressed'::text"
);
pub const FINISHED: &str = email!(
    "update private.relay_email set state=$1,available_at=coalesce($2::text::timestamptz,available_at),lease_until=null,last_outcome=$3,error_code=$4,finished_at=$5::text::timestamptz where state='sending'",
    "$6::text"
);
pub const CONNECTION:&str="with changed as (insert into private.relay_audit(actor_id,settings_version,action,details) values($1::text::uuid,$2,$3,$4::text::jsonb) returning 1)
 insert into private.relay_transitions(actor_id,action) select $1::text::uuid,'mail.'||$3 from changed";
