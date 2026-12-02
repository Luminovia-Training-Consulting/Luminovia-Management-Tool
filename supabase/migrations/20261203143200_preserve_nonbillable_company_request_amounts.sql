begin;

-- Both request reads must suppress the internal zero sentinel used for nonbillable staffing.
create or replace function private.client_requests(p_organisation_id uuid, p_request_id uuid)
returns table (
  id uuid,
  organisation_id uuid,
  organisation_name text,
  title text,
  description text,
  delivery_type text,
  location text,
  time_zone text,
  gross_amount numeric,
  gross_total_amount numeric,
  currency text,
  rate_unit text,
  sessions jsonb,
  topic_ids jsonb,
  status text,
  job_id uuid,
  assigned_lecturer_id uuid,
  assigned_lecturer_name text,
  created_at timestamptz,
  assigned_lecturers jsonb
)
language sql stable security definer set search_path = '' as $$
  select r.id,
         r.organisation_id,
         o.name,
         r.payload->>'title',
         r.payload->>'description',
         r.payload->>'delivery_type',
         r.payload->>'location',
         r.payload->>'time_zone',
         case when not pricing.company_internal then
           coalesce(fee.gross_amount, (r.payload->>'gross_amount')::numeric)
         end,
         case when not pricing.company_internal then
           coalesce(fee.gross_total_amount, (r.payload->>'gross_total_amount')::numeric)
             * coalesce(j.capacity, 1)
         end,
         r.payload->>'currency',
         r.payload->>'rate_unit',
         r.payload->'sessions',
         r.payload->'topic_ids',
         case
           when c.id is not null then 'assigned'
           when r.job_id is not null and j.status = 'draft' then 'submitted'
           else r.status
         end,
         r.job_id,
         c.lecturer_id,
         p.display_name,
         r.created_at,
         coalesce((
           select jsonb_agg(
             jsonb_build_object('id', person.id, 'display_name', person.display_name)
             order by person.display_name, person.id
           )
           from public.job_claims active
           join public.profiles person on person.id = active.lecturer_id
           where active.job_id = r.job_id and active.status = 'confirmed'
         ), '[]'::jsonb)
  from private.client_course_requests r
  join public.organisations o on o.id = r.organisation_id
  left join public.jobs j on j.id = r.job_id
  left join lateral (
    select claim.id, claim.lecturer_id
    from public.job_claims claim
    where claim.job_id = r.job_id and claim.status = 'confirmed'
    order by claim.created_at, claim.id
    limit 1
  ) c on true
  left join public.profiles p on p.id = c.lecturer_id
  left join private.job_commission_offers fee on fee.job_id = r.job_id
  cross join lateral (
    select r.payload ? 'own_lecturers_only'
      and (r.payload->>'gross_total_amount')::numeric = 0 as company_internal
  ) pricing
  where (p_organisation_id is null or r.organisation_id = p_organisation_id)
    and (p_request_id is null or r.id = p_request_id)
    and (private.has_permission('finance.gross.read') or private.client_has_organisation(r.organisation_id))
  order by r.created_at desc, r.id
  limit 500;
$$;

commit;
