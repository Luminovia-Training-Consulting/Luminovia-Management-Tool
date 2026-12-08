begin;

create or replace function private.job_required_profile_matches(p_job uuid, p_lecturer uuid)
returns boolean language plpgsql stable security definer set search_path = '' as $$
begin
  if private.lecturer_takeover_exempt(p_lecturer) then return true; end if;
  if not private.teaching_language_matches((
    select run.teaching_language from public.jobs job
    join public.course_runs run on run.id = job.course_run_id where job.id = p_job
  ), p_lecturer) then return false; end if;
  if not exists (select 1 from private.job_matching_requirements requirement where requirement.job_id = p_job) then
    return true;
  end if;
  return coalesce((
    select (cardinality(req.teaching_languages) = 0 or
      req.teaching_languages <@ coalesce(prefs.teaching_languages, '{}'::text[])) and not exists (
      select 1 from unnest(req.qualification_topics) required(topic_id)
      where not exists (
        select 1 from public.lecturer_topics qualification
        where qualification.user_id = p_lecturer and qualification.topic_id = required.topic_id
          and qualification.verified
          and (qualification.valid_until is null or qualification.valid_until >= (
            select max(session.ends_at) from public.job_sessions session where session.job_id = p_job
          ))
          -- Require the exact qualified evidence version while the rule is active.
          and (not req.document_evidence_required or exists (
            select 1 from private.qualification_states state
            join private.qualification_events attestation
              on attestation.user_id = state.user_id and attestation.topic_id = state.topic_id
              and attestation.version = state.version and attestation.evidence_id = state.evidence_id
              and attestation.action = 'attest' and attestation.verified and attestation.basis = 'document_evidence'
            join private.qualification_evidence evidence on evidence.id = state.evidence_id and evidence.withdrawn_at is null
            join public.document_versions version on version.id = evidence.document_version_id
              and version.status = 'clean' and version.sha256 = evidence.sha256
            join public.documents document on document.id = version.document_id and document.deleted_at is null
              and document.owner_id = p_lecturer and document.kind = 'certificate' and document.scope = 'personal'
            where state.user_id = p_lecturer and state.topic_id = required.topic_id
          ))
      )
    )
    from private.job_matching_requirements req
    left join private.lecturer_matching_preferences prefs on prefs.user_id = p_lecturer
    where req.job_id = p_job
  ), true);
end;
$$;

commit;
