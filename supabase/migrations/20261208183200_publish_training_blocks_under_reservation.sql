begin;

-- Provisional listings explicitly disclose the cancellation window in the
-- native offer, including routes that do not load the training-block review.
create or replace function private.training_block_publication_ready(p_block private.training_block_imports)
returns boolean language sql stable security invoker set search_path = '' as $$
  select nullif(btrim(p_block.reviewed->>'title'), '') is not null
    and nullif(btrim(p_block.reviewed->>'description'), '') is not null
    and (not p_block.provisional or (
      strpos(p_block.reviewed->>'title', 'Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich') > 0
      and strpos(p_block.reviewed->>'description', 'Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich') > 0
    ))
    and nullif(btrim(p_block.reviewed->>'terms'), '') is not null
    and coalesce((p_block.reviewed->>'lecturer_fee_cents')::bigint, 0) > 0
    and coalesce(p_block.reviewed->>'delivery_type', '') in ('online','onsite')
    and (nullif(btrim(p_block.reviewed->>'code'), '') is not null
      or coalesce((p_block.reviewed->>'code_reviewed_unknown')::boolean,false))
    and exists (select 1 from public.job_sessions s where s.job_id = p_block.job_id)
    and not exists (select 1 from public.job_sessions s where s.job_id = p_block.job_id
      and s.starts_at <= statement_timestamp())
$$;

create or replace function private.training_block_eligibility(p_job_id uuid, p_lecturer_id uuid)
returns text language sql stable security definer set search_path = '' as $$
  select coalesce((
    select case
      when job.status <> 'published' or not block.authorized_publication
        or (job.claim_deadline is not null and job.claim_deadline <= statement_timestamp())
        or exists (select 1 from public.job_sessions s where s.job_id = job.id and s.starts_at <= statement_timestamp())
        or private.job_lecturer_blocked(job.id, p_lecturer_id) then 'unavailable'
      when block.provisional then 'interest'
      when qualification.state = 'completed' then 'self_claim'
      when qualification.state = 'qualified' then 'reserve'
      else 'interest'
    end
    from private.training_block_imports block
    join public.jobs job on job.id = block.job_id
    left join private.training_module_qualifications qualification on qualification.organisation_id = block.organisation_id
      and qualification.module_key = block.module_key and qualification.lecturer_id = p_lecturer_id
    where block.job_id = p_job_id
  ), 'unavailable')
$$;

-- Every confirmed claim is independently checked through the eligibility
-- trigger. The native offer guard also denies a provisional filled state.
create or replace function private.guard_training_block_offer()
returns trigger language plpgsql security definer set search_path = '' as $$
declare
  block private.training_block_imports;
begin
  if tg_op = 'UPDATE' then
    select * into block from private.training_block_imports where job_id = old.id;
    if found and new.course_run_id is distinct from block.course_run_id then
      raise exception 'training_block_course_immutable' using errcode = '22023';
    end if;
  end if;
  select * into block from private.training_block_imports where course_run_id = new.course_run_id;
  if not found then return new; end if;
  if new.id <> block.job_id then raise exception 'training_block_offer_exists' using errcode = '22023'; end if;
  if new.status in ('published','filled') then
    if not block.authorized_publication or (block.provisional and new.status = 'filled')
      or new.title is distinct from block.reviewed->>'title'
      or new.description is distinct from block.reviewed->>'description'
      or new.terms is distinct from block.reviewed->>'terms'
      or new.amount is distinct from (block.reviewed->>'lecturer_fee_cents')::numeric / 100
      or new.total_amount is distinct from new.amount or new.rate_unit <> 'fixed_total' or new.currency <> 'EUR' then
      raise exception 'training_block_review_required' using errcode = '22023';
    end if;
  end if;
  if tg_op = 'UPDATE' and old.status in ('published','filled') and new.status not in ('published','filled') then
    update private.training_block_imports set authorized_publication = false where job_id = block.job_id;
  end if;
  return new;
end;
$$;

commit;
