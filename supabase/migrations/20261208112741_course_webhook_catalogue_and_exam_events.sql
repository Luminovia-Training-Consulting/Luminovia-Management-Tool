begin;

-- Catalogue titles live on templates, while every event ID remains scoped
-- to an individual, currently published course in its own company.
create function private.company_course_webhook_template_title_changed()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  perform private.enqueue_company_course_webhook(run.id, run.organisation_id, 'course.updated')
  from public.course_runs run
  where run.template_id = new.id
    and run.published and run.archived_at is null
    and exists (
      select 1
      from private.company_course_webhooks subscription
      join private.company_integration_keys key on key.id = subscription.integration_id
      where key.organisation_id = run.organisation_id
        and subscription.accounting_issuer is null
        and private.company_course_webhook_has_scope(key, subscription)
    );
  return null;
end;
$$;

create trigger company_course_webhook_template_title_changed
  after update of title on public.course_templates for each row
  when (old.title is distinct from new.title)
  execute function private.company_course_webhook_template_title_changed();

-- Publishing a native text revision does not write the PDF exam records.
create function private.company_course_webhook_text_exam_published()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  perform private.enqueue_company_course_webhook(run.id, run.organisation_id, 'course.exam_published', true)
  from public.course_runs run
  where run.id = new.run_id and run.organisation_id is not null
    and run.published and run.archived_at is null;
  return null;
end;
$$;

create trigger company_course_webhook_text_exam_published
  after update of published_at on private.course_text_exam_versions for each row
  when (old.published_at is null and new.published_at is not null)
  execute function private.company_course_webhook_text_exam_published();

revoke all on function private.company_course_webhook_template_title_changed(),
  private.company_course_webhook_text_exam_published() from public, anon, authenticated, service_role;

-- The same event ID must produce the same timestamp bytes on every retry.
alter function private.prepare_company_course_webhook(uuid, uuid) set timezone to 'UTC';

commit;
