//! Exact previous wire signatures for the reader installer only.
pub(super) const SERIES_VERSIONS: &str = "select id::text,version from private.series_versions where id=any($1::text[]::uuid[]) limit 50001";
pub(super) const SUBMISSION_VERSIONS: &str = "select id::text,version from private.series_versions where mine and id=any($1::text[]::uuid[]) limit 50001";
pub(super) const SERIES: &str = "select c.id::text,c.title,c.status,c.currency,c.mine,c.company_internal,c.total_amount::text,c.invoiced,
        c.contract_id::text,c.created_at::text,c.amendment::text,c.amended,
        exists(select from private.series_exceptions e where e.claim_id=c.id and e.revoked_at is null) as exception,
        exists(select from private.series_corrections a where a.claim_id=c.id and a.withdrawn_at is null) as correction
        from private.series_terms c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number limit 50001";
pub(super) const SUBMISSION: &str = "select c.id::text,c.job_id::text,c.status,c.invoiced,c.company_internal,s.currency::text,
 s.amended,s.total_amount::text,s.amendment::text from private.case_claims c
 join private.series_terms s on s.id=c.id
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on s.id=picked.claim_key and s.version is not distinct from picked.revision_number where c.mine order by c.id limit 50001";
pub(super) const CORRECTION_VERSIONS: &str =
    "select id::text,version from private.correction_versions
 where id in (select c.id from private.correction_claim_index c order by c.id limit 2) limit 50001";
pub(super) const CORRECTION:&str="select id::text,lecturer_id::text,own,amount::text,total_amount::text,terms,rate_unit,currency,contract_id::text,ledger,gross_amount::text,gross_total_amount::text,organisation_id::text,ledger_currency,accepted::text,version,invoiced,under_review,billed,reserved
 from private.correction_terms_v2 c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number
 order by c.id limit 2";
pub(super) const CHANGE_VERSIONS: &str = "select id::text,version from private.change_versions where id=any($1::text[]::uuid[]) limit 50001";
pub(super) const CHANGE:&str="select id::text,job_id::text,lecturer_id::text,course_run_id::text,staff,commissioned,
 claim_status::text,title,time_zone,delivery_type,location,description,lifecycle_version,job_status::text,capacity::integer,company_internal,
 amount::text,total_amount::text,currency,rate_unit,terms,display_name,version,accepted::text,effective_rate,effective_total,requires_contract,teacher,replacement,released,submitted,readiness_version,meeting_url,
 gross_amount::text,gross_total_amount::text,gross_currency,ledger_company::text,run_company::text,disclosed,sibling,invoiced,billed,under_review,reserved,requested,request_kind_matches,request_run_matches,evidence
 from private.change_source_v4 c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number limit 50001";
pub(super) const AMOUNTS: &str = "select a.id::text,a.job_id::text,a.title,a.company_internal,a.total_amount::text,a.currency,a.revised,a.revised_currency
         from unnest($1::text[]::uuid[],$2::integer[]) picked(id,version)
         join private.discovery_owned_amounts a on a.id=picked.id and a.version is not distinct from picked.version
         order by a.job_id,a.id limit 251";
