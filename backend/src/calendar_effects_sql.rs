//! Calendar actions whose validated wire SQL also identifies the narrow
//! writer hook. The version tag distinguishes an older binary during rollout.
pub const PROFILE: &str = "select id from private.calendar_locked_profile for share";

pub const AVAILABLE_EDIT: &str = "update private.personal_write_availability set kind=$2,starts_at=$3::text::timestamptz,ends_at=$4::text::timestamptz,time_zone=$5,
         notes=$6,share_with_management=$7,version=$8,updated_at=$9::text::timestamptz where id=$1::text::uuid and version=$10 /* calendar-v1 */";
pub const AVAILABLE_CREATE: &str = "insert into private.personal_write_availability(id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management)
            values($1::text::uuid,auth.uid(),$2,$3::text::timestamptz,$4::text::timestamptz,$5,$6,$7) /* calendar-v1 */";
pub const EDIT: &str = "update private.planner_write_events set title=$1,description=$2,meeting_url=$3,starts_at=$4::text::timestamptz,
 ends_at=$5::text::timestamptz,time_zone=$6,edit_version=$7 where id=$8::text::uuid and edit_version=$9 returning id::text,edit_version /* calendar-v1 */";
pub const ADD: &str = "insert into private.planner_write_events(user_id,title,description,meeting_url,starts_at,ends_at,time_zone)
 values(auth.uid(),$1,$2,$3,$4::text::timestamptz,$5::text::timestamptz,$6) returning id::text,edit_version /* calendar-v1 */";
pub const SERIES: &str = "insert into private.planner_write_events(user_id,title,description,meeting_url,time_zone,starts_at,ends_at,recurrence_series_id)
 select auth.uid(),$1,$2,$3,$4,e.a::timestamptz,e.b::timestamptz,$5::text::uuid from unnest($6::text[],$7::text[]) as e(a,b) /* calendar-v1 */";
pub const IMPORT: &str = "insert into private.planner_write_events(user_id,title,description,starts_at,ends_at,time_zone,import_key)
 select auth.uid(),e.title,e.description,e.a::timestamptz,e.b::timestamptz,e.zone,e.uid
 from unnest($1::text[],$2::text[],$3::text[],$4::text[],$5::text[],$6::text[]) as e(title,description,a,b,zone,uid)
 on conflict do nothing /* calendar-v1 */";
