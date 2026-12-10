begin;

-- Installation-local API credentials are separate from GoTrue sessions and
-- organisation keys. Only the digest of each returned-once secret is stored.
create table private.account_api_access (
  user_id uuid primary key references public.profiles(id) on delete cascade,
  scopes text[] not null default '{}',
  check (array_position(scopes, null) is null and scopes <@ array['planning.read', 'planning.write'])
);
create table private.account_api_tokens (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.profiles(id) on delete cascade,
  label text not null check (char_length(label) between 1 and 120),
  scopes text[] not null check (cardinality(scopes) between 1 and 2
    and array_position(scopes, null) is null and scopes <@ array['planning.read', 'planning.write']),
  secret_hash bytea not null check (octet_length(secret_hash) = 32),
  created_at timestamptz not null default clock_timestamp(),
  expires_at timestamptz not null,
  revoked_at timestamptz,
  last_used_at timestamptz,
  window_started_at timestamptz,
  window_requests integer not null default 0
);
create index account_api_tokens_user_created on private.account_api_tokens(user_id, created_at desc, id);
alter table private.account_api_access enable row level security;
alter table private.account_api_tokens enable row level security;
revoke all on private.account_api_access, private.account_api_tokens from public, anon, authenticated, service_role;

-- Opening administration uses the current human session, including the native
-- password/MFA policy. API credentials cannot reach any management RPC.
create function private.require_account_api_admin(p_user_id uuid)
returns void language plpgsql stable security invoker set search_path = '' as $$
begin
  if (select edition from private.installation_identity where singleton) is distinct from 'internal'
    or not private.has_role(array['admin']) or not private.has_permission('users.manage')
    or not exists(select 1 from public.profiles where id = p_user_id) then
    raise insufficient_privilege;
  end if;
end;
$$;

-- The account needs a live planning capability. A machine has no human MFA
-- proof, so admins subject to the configured native policy are ineligible.
create function private.account_api_target_eligible(p_user_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select (select edition from private.installation_identity where singleton) is not distinct from 'internal'
    and exists (
      select 1 from public.profiles profile join auth.users identity on identity.id = profile.id
      where profile.id = p_user_id and profile.active
        and identity.email_confirmed_at is not null
        and (to_jsonb(identity)->>'deleted_at') is null
        and coalesce((to_jsonb(identity)->>'banned_until')::timestamptz <= now(), true)
        and not exists(select 1 from private.account_password_setup pending where pending.user_id = profile.id)
    ) and exists (
      select 1 from public.user_roles membership join public.role_permissions permission using (role)
      where membership.user_id = p_user_id and membership.role in ('admin','management')
        and permission.permission in ('courses.manage','jobs.manage')
    ) and not exists (
      select 1 from private.privileged_authenticator_policy policy
      where policy.singleton and exists (
        select 1 from public.user_roles membership where membership.user_id = p_user_id and membership.role = 'admin'
      ) and (policy.mode = 'required' or (policy.mode = 'enrolment' and private.has_verified_portal_authenticator(p_user_id)))
    );
$$;

-- Normalise empty/read/write scope sets and reject duplicates, NULLs and labels
-- outside the supported permission vocabulary.
create function private.normalise_account_api_scopes(p_scopes text[])
returns text[] language plpgsql immutable security invoker set search_path = '' as $$
begin
  if p_scopes is null or cardinality(p_scopes) > 2 or coalesce(array_ndims(p_scopes), 1) <> 1
    or array_position(p_scopes, null) is not null or not p_scopes <@ array['planning.read','planning.write']
    or cardinality(p_scopes) <> (select count(distinct value) from unnest(p_scopes) value) then
    raise invalid_parameter_value;
  end if;
  return array(select value from unnest(p_scopes) value order by value);
end;
$$;

create function private.account_api_token_metadata(p_token private.account_api_tokens)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select jsonb_build_object('id',p_token.id,'label',p_token.label,'scopes',p_token.scopes,
    'created_at',p_token.created_at,'expires_at',p_token.expires_at,'last_used_at',p_token.last_used_at,
    'revoked_at',p_token.revoked_at)
$$;

create function private.account_api_access(p_user_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_account_api_admin(p_user_id);
  return jsonb_build_object('eligible', private.account_api_target_eligible(p_user_id),
    'scopes',coalesce((select scopes from private.account_api_access where user_id = p_user_id),'{}'::text[]),
    'tokens',coalesce((select jsonb_agg(private.account_api_token_metadata(token.row) order by
      token.active desc, (token.row).created_at desc, (token.row).id) from (
      select token as row, (token.revoked_at is null and token.expires_at > now()) as active
      from private.account_api_tokens token where token.user_id = p_user_id
      order by active desc, token.created_at desc, token.id limit 100
    ) token),'[]'::jsonb));
end;
$$;

create function private.set_account_api_access(p_user_id uuid, p_scopes text[], p_expected_scopes text[])
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  new_scopes text[];
  current_scopes text[];
begin
  perform private.require_account_api_admin(p_user_id);
  new_scopes := private.normalise_account_api_scopes(p_scopes);
  -- The account row serializes all administrative mutations for this target.
  perform 1 from public.profiles where id = p_user_id for no key update;
  if not found then raise insufficient_privilege; end if;
  perform private.require_account_api_admin(p_user_id);
  if cardinality(new_scopes) > 0 and not private.account_api_target_eligible(p_user_id) then
    raise insufficient_privilege;
  end if;
  current_scopes := coalesce((select scopes from private.account_api_access where user_id = p_user_id),'{}'::text[]);
  if p_expected_scopes is not null and current_scopes <> private.normalise_account_api_scopes(p_expected_scopes) then
    raise serialization_failure using message = 'Account API permissions changed';
  end if;
  if current_scopes is distinct from new_scopes then
    insert into private.account_api_access(user_id, scopes) values (p_user_id,new_scopes)
    on conflict (user_id) do update set scopes = excluded.scopes;
    -- A narrower grant permanently revokes affected credentials, including any
    -- with one remaining scope. Expanding it later never resurrects a token.
    update private.account_api_tokens set revoked_at = clock_timestamp()
      where user_id = p_user_id and revoked_at is null and not scopes <@ new_scopes;
    insert into public.audit_events(actor_id,action,resource_id,details)
      values(auth.uid(),'account.api_access_changed',p_user_id,jsonb_build_object('scopes',new_scopes));
  end if;
  return private.account_api_access(p_user_id);
end;
$$;

create function private.issue_account_api_token(p_user_id uuid, p_label text, p_scopes text[], p_days integer)
returns jsonb language plpgsql security definer set search_path = '' set timezone = 'UTC' as $$
declare
  token private.account_api_tokens;
  approved_scopes text[];
  token_scopes text[];
  secret text;
begin
  perform private.require_account_api_admin(p_user_id);
  token_scopes := private.normalise_account_api_scopes(p_scopes);
  if cardinality(token_scopes) = 0 or p_days is null or p_days not between 1 and 90 or p_label is null
    or char_length(btrim(p_label)) not between 1 and 120 or p_label ~ '[[:cntrl:]]' then
    raise invalid_parameter_value;
  end if;
  perform 1 from public.profiles where id = p_user_id for no key update;
  if not found then raise insufficient_privilege; end if;
  perform private.require_account_api_admin(p_user_id);
  approved_scopes := coalesce((select scopes from private.account_api_access where user_id = p_user_id),'{}'::text[]);
  if not private.account_api_target_eligible(p_user_id) or not token_scopes <@ approved_scopes then
    raise insufficient_privilege;
  end if;
  if (select count(*) from private.account_api_tokens
      where user_id = p_user_id and revoked_at is null and expires_at > clock_timestamp()) >= 10 then
    raise program_limit_exceeded using message = 'Too many active account API tokens';
  end if;
  secret := encode(extensions.gen_random_bytes(32),'hex');
  insert into private.account_api_tokens(user_id,label,scopes,secret_hash,expires_at)
  values(p_user_id,btrim(p_label),token_scopes,sha256(convert_to(secret,'UTF8')),clock_timestamp() + make_interval(days => p_days))
  returning * into token;
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(auth.uid(),'account.api_token_issued',token.id,jsonb_build_object('user_id',p_user_id,'scopes',token_scopes));
  return jsonb_build_object('token',private.account_api_token_metadata(token),
    'credential','lvp_' || token.id::text || '_' || secret);
end;
$$;

create function private.revoke_account_api_token(p_user_id uuid, p_token_id uuid)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare token private.account_api_tokens;
begin
  perform private.require_account_api_admin(p_user_id);
  select * into token from private.account_api_tokens
    where user_id = p_user_id and id = p_token_id for update;
  if not found then raise insufficient_privilege; end if;
  perform private.require_account_api_admin(p_user_id);
  if token.revoked_at is null then
    update private.account_api_tokens set revoked_at = clock_timestamp()
      where id = token.id returning * into token;
    insert into public.audit_events(actor_id,action,resource_id,details)
      values(auth.uid(),'account.api_token_revoked',token.id,jsonb_build_object('user_id',p_user_id));
  end if;
  return private.account_api_token_metadata(token);
end;
$$;

create function public.account_api_access(p_user_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$select private.account_api_access(p_user_id)$$;
create function public.set_account_api_access(p_user_id uuid,p_scopes text[],p_expected_scopes text[] default null)
returns jsonb language sql security invoker set search_path = '' as $$select private.set_account_api_access(p_user_id,p_scopes,p_expected_scopes)$$;
create function public.issue_account_api_token(p_user_id uuid,p_label text,p_scopes text[],p_days integer)
returns jsonb language sql security invoker set search_path = '' as $$select private.issue_account_api_token(p_user_id,p_label,p_scopes,p_days)$$;
create function public.revoke_account_api_token(p_user_id uuid,p_token_id uuid)
returns jsonb language sql security invoker set search_path = '' as $$select private.revoke_account_api_token(p_user_id,p_token_id)$$;

-- This closed dispatcher is the only token data surface. It supplies the
-- account identity for vetted native planning operations within this request
-- and reuses their live role, field, record, audit and revision authority.
create function private.use_account_api_token(p_id uuid,p_secret_hash text,p_operation text,p_input jsonb)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  token private.account_api_tokens;
  token_user uuid;
  current_scopes text[];
  current_time_at timestamptz;
  native_result jsonb;
  operation jsonb;
  prior_claims text := current_setting('request.jwt.claims',true);
  prior_sub text := current_setting('request.jwt.claim.sub',true);
  prior_role text := current_setting('request.jwt.claim.role',true);
  lifecycle_fields constant text[] := array['status','published','archived'];
begin
  if p_id is null or p_secret_hash is null or p_secret_hash !~ '^[0-9a-f]{64}$' then
    return jsonb_build_object('error','PT401');
  end if;
  -- Acquire the account before the token, matching scope changes and the
  -- profile lock taken by the native planner. Recheck the token after both.
  -- Invalid credentials do not touch usage metadata or the rate budget.
  select user_id into token_user from private.account_api_tokens
    where id = p_id and secret_hash = decode(p_secret_hash,'hex');
  if not found then return jsonb_build_object('error','PT401'); end if;
  perform 1 from public.profiles where id = token_user for share;
  if not found then return jsonb_build_object('error','PT401'); end if;
  select * into token from private.account_api_tokens
    where id = p_id and user_id = token_user and secret_hash = decode(p_secret_hash,'hex') for update;
  current_time_at := clock_timestamp();
  if not found or token.expires_at <= current_time_at or token.revoked_at is not null
    or not private.account_api_target_eligible(token.user_id) then
    return jsonb_build_object('error','PT401');
  end if;
  current_scopes := coalesce((select scopes from private.account_api_access where user_id = token.user_id),'{}'::text[]);
  if not token.scopes <@ current_scopes then return jsonb_build_object('error','PT401'); end if;
  if token.window_started_at > current_time_at - interval '1 minute' and token.window_requests >= 60 then
    return jsonb_build_object('error','PT429');
  end if;
  update private.account_api_tokens set
    window_requests = case when token.window_started_at > current_time_at - interval '1 minute'
      then token.window_requests + 1 else 1 end,
    window_started_at = case when token.window_started_at > current_time_at - interval '1 minute'
      then token.window_started_at else current_time_at end
    where id = token.id;

  -- Rejected actions and native exceptions also consume the budget. The
  -- subtransaction rolls back native work and restores claims on failure; a
  -- safe SQLSTATE envelope lets the surrounding rate-limit touch still commit.
  begin
    perform set_config('request.jwt.claims',jsonb_build_object('sub',token.user_id,'role','authenticated','aal','aal1')::text,true);
    perform set_config('request.jwt.claim.sub',token.user_id::text,true);
    perform set_config('request.jwt.claim.role','authenticated',true);
    if not private.actor_active() then raise sqlstate 'PT401'; end if;
    if jsonb_typeof(p_input) is distinct from 'object' or pg_column_size(p_input) > 524288 then
      raise invalid_parameter_value;
    end if;
    case p_operation
      when 'token_planning_targets' then
        if not 'planning.read' = any(token.scopes)
          or coalesce(p_input->>'p_kind','') not in ('course_template','course_run','job') then
          raise sqlstate 'PT403';
        end if;
        if p_input - array['p_kind','p_query','p_after_id','p_limit'] <> '{}'::jsonb then
          raise invalid_parameter_value;
        end if;
        native_result := private.platform_json_targets(p_input->>'p_kind',p_input->>'p_query',
          (p_input->>'p_after_id')::uuid,(p_input->>'p_limit')::integer);
      when 'token_planning_plan' then
        if p_input - array['p_document','p_request_id','p_apply'] <> '{}'::jsonb
          or jsonb_typeof(p_input->'p_document'->'operations') is distinct from 'array'
          or jsonb_typeof(p_input->'p_apply') is distinct from 'boolean'
          or jsonb_typeof(p_input->'p_request_id') is distinct from 'string' then
          raise invalid_parameter_value;
        end if;
        -- The native validator enforces the full document, version, values,
        -- request and record shape. Scope-check every leg even for rehearsal.
        for operation in select value from jsonb_array_elements(p_input->'p_document'->'operations') loop
          if coalesce(operation->>'kind','') not in ('course_template','course_run','job')
            or not (case operation->>'action'
              when 'read' then 'planning.read' = any(token.scopes)
              when 'update' then 'planning.write' = any(token.scopes)
                and not coalesce(operation->'values' ?| lifecycle_fields,false)
              else false end) then
            raise sqlstate 'PT403';
          end if;
          -- Receipt replay skips the native writer, so recheck its current
          -- resource-family capability before asking for any result.
          if not (case operation->>'kind'
            when 'job' then private.job_direct_edit_allowed()
            else private.has_permission('courses.manage') end) then
            raise insufficient_privilege;
          end if;
        end loop;
        native_result := private.platform_json_plan(p_input->'p_document',
          (p_input->>'p_request_id')::uuid,(p_input->>'p_apply')::boolean);
        -- Native human editors can also update lifecycle fields. Keep their
        -- current values readable, while describing only machine-editable fields.
        native_result := jsonb_set(native_result,'{results}',(
          select jsonb_agg(case when jsonb_typeof(item->'editable') = 'array'
            then jsonb_set(item,'{editable}',(item->'editable') - lifecycle_fields)
            else item end order by position)
          from jsonb_array_elements(native_result->'results') with ordinality entries(item,position)
        ));
      else
        raise sqlstate 'PT403';
    end case;
    perform set_config('request.jwt.claims',coalesce(prior_claims,''),true);
    perform set_config('request.jwt.claim.sub',coalesce(prior_sub,''),true);
    perform set_config('request.jwt.claim.role',coalesce(prior_role,''),true);
  exception when others then
    return jsonb_build_object('error',sqlstate);
  end;
  update private.account_api_tokens set last_used_at = clock_timestamp() where id = token.id;
  return native_result;
end;
$$;

create function public.use_account_api_token(p_id uuid,p_secret_hash text,p_operation text,p_input jsonb)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.use_account_api_token(p_id,p_secret_hash,p_operation,p_input)
$$;

revoke all on function private.require_account_api_admin(uuid), private.account_api_target_eligible(uuid),
  private.normalise_account_api_scopes(text[]), private.account_api_token_metadata(private.account_api_tokens),
  private.account_api_access(uuid), public.account_api_access(uuid),
  private.set_account_api_access(uuid,text[],text[]), public.set_account_api_access(uuid,text[],text[]),
  private.issue_account_api_token(uuid,text,text[],integer), public.issue_account_api_token(uuid,text,text[],integer),
  private.revoke_account_api_token(uuid,uuid), public.revoke_account_api_token(uuid,uuid),
  private.use_account_api_token(uuid,text,text,jsonb), public.use_account_api_token(uuid,text,text,jsonb)
  from public, anon, authenticated, service_role;
grant execute on function private.account_api_access(uuid), public.account_api_access(uuid),
  private.set_account_api_access(uuid,text[],text[]), public.set_account_api_access(uuid,text[],text[]),
  private.issue_account_api_token(uuid,text,text[],integer), public.issue_account_api_token(uuid,text,text[],integer),
  private.revoke_account_api_token(uuid,uuid), public.revoke_account_api_token(uuid,uuid) to authenticated;
grant execute on function private.use_account_api_token(uuid,text,text,jsonb), public.use_account_api_token(uuid,text,text,jsonb)
  to service_role;

notify pgrst, 'reload schema';
commit;
