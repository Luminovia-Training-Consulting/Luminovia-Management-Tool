//! Shared with the offline trigger installer for exact statement fingerprints.
pub(crate) const INSERT:&str="insert into private.commission_quote(job_id,organisation_id,gross_amount,gross_total_amount,
 platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,
 regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at)
 values($1::text::uuid,$2::text::uuid,$3::text::numeric,$4::text::numeric,$5::text::numeric,$6::text::numeric,
 $7::text::numeric,$8::text::numeric,$9,'role_split',$10::text::numeric,$11::text::numeric,$12,$13::text::numeric,
 $14::text::numeric,$15::text::numeric,$16::text::timestamptz)";
pub(crate) const UPDATE:&str="update private.commission_quote set organisation_id=$2::text::uuid,gross_amount=$3::text::numeric,
 gross_total_amount=$4::text::numeric,platform_percent=$5::text::numeric,platform_total_amount=$6::text::numeric,
 lecturer_net_amount=$7::text::numeric,lecturer_net_total_amount=$8::text::numeric,currency=$9,pricing_mode='role_split',
 regular_percent=$10::text::numeric,senior_percent=$11::text::numeric,policy_version=$12,platform_percent_override=$13::text::numeric,
 platform_share_per_teaching_day=$14::text::numeric,platform_share_fixed_total=$15::text::numeric,updated_at=$16::text::timestamptz
 where job_id=$1::text::uuid";
