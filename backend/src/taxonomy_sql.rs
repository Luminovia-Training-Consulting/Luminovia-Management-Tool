//! Exact statements used by both command handlers and the offline installer.
pub(crate) const OWNER_LOCK: &str = "select r.organisation_id::text,t.owner_organisation_id::text
 from private.taxonomy_changed_runs r join private.taxonomy_run_templates t on t.id=r.template_id
 where r.id=any($1::text[]::uuid[]) order by t.id for share of t";
pub(crate) const TOPIC_LOCK: &str =
    "select archived_at is null from private.taxonomy_selected_topics t
 where t.id=any($1::text[]::uuid[]) order by t.id for share";
// Topic writes
pub(crate) const OWN_EXPERTISE: &str = "insert into private.own_expertise_links(user_id,topic_id) values(auth.uid(),$1::text::uuid) on conflict do nothing";
pub(crate) const LECTURER: &str = "insert into private.catalogue_edit_expertise(user_id,topic_id) values($1::text::uuid,$2::text::uuid) on conflict do nothing";
pub(crate) const EDIT_TEMPLATE: &str = "insert into private.edit_topic(template_id,topic_id) select $1::text::uuid,id::uuid from unnest($2::text[]) as x(id)";
pub(crate) const IMPORT_TEMPLATE: &str = "insert into private.import_taxonomy(template_id,topic_id)
                select $1::text::uuid,t::uuid from unnest($2::text[]) as x(t)";
pub(crate) const IMPORT_JOB: &str = "insert into private.import_requirements(job_id,topic_id)
                select $1::text::uuid,t::uuid from unnest($2::text[]) as x(t)";
pub(crate) const PLAN_JOB: &str = "insert into private.plan_cat_requirements(job_id,topic_id) select $1::text::uuid,unnest($2::text[]::uuid[])";
pub(crate) const CREATE_TEMPLATE: &str = "insert into private.create_job_topics(template_id,topic_id) select $1::text::uuid,unnest($2::text[]::uuid[])";
pub(crate) const CREATE_JOB: &str = "insert into private.create_job_requirements(job_id,topic_id) select $1::text::uuid,unnest($2::text[]::uuid[])";
pub(crate) const EDIT_JOB: &str = "insert into private.lifecycle_subjects(job_id,topic_id) select $1::text::uuid,id from private.market_topics where id=any($2::text[]::uuid[])";
pub(crate) const COPY_JOB: &str = "insert into private.lifecycle_subjects(job_id,topic_id) select $2::text::uuid,topic_id from private.lifecycle_subjects where job_id=$1::text::uuid";
pub(crate) const REPLACEMENT: &str = "insert into private.sick_needs(job_id,topic_id) select $1::text::uuid,topic_id from private.sick_topics";
pub(crate) const CREATOR_COPY: &str = "insert into private.creator_copy_topics(template_id,topic_id) select $2::text::uuid,topic_id from private.creator_copy_topics where template_id=$1::text::uuid";
pub(crate) const SERIES_COPY: &str = "insert into private.copy_write_topics(template_id,topic_id) select $1::text::uuid,topic_id from private.copy_write_topics where template_id=$2::text::uuid";
pub(crate) const ARCHIVE: &str = "update private.archive_write_runs r set published=v.published,archived_at=v.at_time::timestamptz from unnest($1::text[],$2::boolean[],$3::text[]) v(key,published,at_time) where r.id=v.key::uuid";
