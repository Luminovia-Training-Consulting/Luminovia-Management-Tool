begin;

-- Project the order link through the same current recipient and ownership
-- checks used for the title. A staff-created job can have no request.
create function private.customer_order_receipt_target(p_user uuid, p_kind text, p_resource uuid)
returns table(title text, request_id uuid)
language sql stable set search_path = '' as $$
  select case when request.id is not null then request.payload->>'title' else job.title end,
    coalesce(request.id, linked_request.id)
  from private.customer_order_receipts receipt
  join public.notifications notice on notice.id = receipt.notification_id
  left join private.client_course_requests request on request.id = receipt.request_id
  left join public.job_claims claim on claim.id = receipt.claim_id
  left join public.jobs job on job.id = claim.job_id
  left join private.client_course_requests linked_request on linked_request.job_id = job.id
    and linked_request.organisation_id = receipt.organisation_id
  where notice.user_id = p_user and notice.kind = p_kind and notice.resource_id = p_resource
    and (select edition from private.installation_identity) = 'internal'
    and receipt.organisation_id = coalesce(request.organisation_id, private.customer_order_job_organisation(job.id))
    and (request.id is not null or (claim.status = 'confirmed' and job.status in ('filled', 'published')))
    and exists (
      select 1 from private.customer_order_contact_accounts(receipt.organisation_id) account where account.user_id = p_user
    );
$$;

revoke all on function private.customer_order_receipt_target(uuid,text,uuid)
  from public, anon, authenticated, service_role;

create or replace function private.customer_order_receipt_title(p_user uuid, p_kind text, p_resource uuid)
returns text language sql stable set search_path = '' as $$
  select target.title from private.customer_order_receipt_target(p_user, p_kind, p_resource) target;
$$;

create or replace function private.notification_target(p_kind text, p_resource uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  heading text;
  order_request uuid;
begin
  if p_kind = 'invoice_received_for_review' then
    return jsonb_build_object('href',
      case when private.invoice_submission_notice_visible(p_resource) then '/finance' end,
      'title', '');
  end if;
  if not private.customer_order_mail_kind(p_kind) then
    return private.notification_target_before_customer_order_receipt(p_kind, p_resource);
  end if;
  select target.title, target.request_id into heading, order_request
  from private.customer_order_receipt_target(auth.uid(), p_kind, p_resource) target;
  return jsonb_build_object('href', case when heading is not null then
    coalesce('/client?request=' || order_request, '/client')
  end, 'title', coalesce(heading, ''));
end;
$$;

-- Extend the current prepared envelope after its lease and eligibility checks.
-- The worker receives a UUID and constructs a link on its configured origin.
do $migration$
declare
  change record;
  definition text := pg_catalog.pg_get_functiondef(
    'private.prepare_notification_email(uuid,uuid)'::regprocedure);
begin
  for change in select * from (values
    ($old$defer_until timestamptz; offer jsonb;$old$,
      $new$defer_until timestamptz; offer jsonb; order_heading text; order_request uuid;$new$),
    ($old$offer := private.course_offer_mail_payload(n.user_id, n.resource_id);
 end if;$old$,
      $new$offer := private.course_offer_mail_payload(n.user_id, n.resource_id);
 elsif private.customer_order_mail_kind(n.kind) then
  select target.title, target.request_id into order_heading, order_request
  from private.customer_order_receipt_target(n.user_id, n.kind, n.resource_id) target;
 end if;$new$),
    ($old$then private.customer_order_receipt_title(n.user_id,n.kind,n.resource_id) is not null$old$,
      $new$then order_heading is not null$new$),
    ($old$then jsonb_build_object('offer', offer) else '{}'::jsonb end;$old$,
      $new$then jsonb_build_object('offer', offer) else '{}'::jsonb end
  || case when order_request is not null then jsonb_build_object('customer_order_request_id', order_request)
    else '{}'::jsonb end;$new$)
  ) changes(anchor, replacement) loop
    if cardinality(string_to_array(definition, change.anchor)) <> 2 then
      raise exception 'Expected one customer order mail preparation boundary: %', change.anchor;
    end if;
    definition := replace(definition, change.anchor, change.replacement);
  end loop;
  execute definition;
end;
$migration$;

commit;
