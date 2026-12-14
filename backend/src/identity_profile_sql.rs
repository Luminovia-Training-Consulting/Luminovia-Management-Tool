//! The worker and the profile trigger installer share these exact bytes.
//! Only the display reference may collide. A duplicate user ID must abort.
pub(crate) const INITIALIZE: &str = r#"with created as (
 insert into private.identity_initial_profile(id,luminovia_user_id)
 values($1::text::uuid,$2)
 on conflict(luminovia_user_id) do nothing
 returning id,time_zone,active
), delivery as (
 insert into private.identity_initial_delivery(user_id,time_zone)
 select id,time_zone from created returning user_id
), inbox as (
 insert into private.identity_initial_inbox(user_id)
 select id from created on conflict(user_id) do nothing returning user_id
)
select (select active from created),exists(select from delivery),exists(select from inbox)"#;
