//! Optional final step after --deletion-all, in the explicit executor installer
//! transaction. Never install the preview role or its command grants on the
//! executor. Reinstalling the preview views alone closes the execution gates.
use std::io::{self, Write};

fn invalid() -> io::Error {
    io::Error::other("unexpected deletion projection template")
}

// Read only the fixed SQL emitted by the current binary. Never splice database
// definitions, saved predicates or operator-supplied SQL into these views.
fn section<'a>(sql: &'a str, start: &str, end: &str) -> io::Result<&'a str> {
    let (_, tail) = sql.split_once(start).ok_or_else(invalid)?;
    if tail.contains(start) {
        return Err(invalid());
    }
    Ok(tail.split_once(end).ok_or_else(invalid)?.0)
}

fn actor(sql: &str, name: &str) -> io::Result<String> {
    let prefix = format!("create or replace view private.deletion_{name}_actor ");
    let body = section(sql, &prefix, ";")?;
    if !body.contains("current_user=session_user")
        || !body.contains("('/rpc/deletion_preview','/rpc/deletion_confirm')")
    {
        return Err(invalid());
    }
    Ok(format!("{prefix}{body}"))
}

// Preserve the installed preview definition, adding a separate branch only
// for a confirmed non-owner material. Reuse its original job, roles, evidence
// and billing restrictions. A confirmed document must already be marked.
fn document(sql: &str) -> io::Result<String> {
    let prefix = "create or replace view private.deletion_document_target ";
    let body = section(sql, prefix, ";")?;
    let material = section(
        body,
        "(d.owner_id=a.id or (",
        " and not exists(select from private.deletion_operations o where",
    )?;
    let original = "and d.deleted_at is null and";
    if material.matches(original).count() != 1
        || !material.starts_with("d.scope in ('job_before','job_after') and d.kind='material'")
        || !material.contains("r.permission='jobs.manage'")
    {
        return Err(invalid());
    }
    let confirmed = material.replace(original, "and d.deleted_at is not null and");
    Ok(format!(
        r#"{prefix}{body}
 union all
 select d.id,false,false from public.documents d
 join private.deletion_other_actor a on a.kind='document' and a.target=d.id
 join private.deletion_execution_context e on e.id=a.id and e.target=d.id
 where not e.applied and e.kind='document' and e.admin
 and d.owner_id is distinct from a.id and {confirmed};"#
    ))
}

pub(crate) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    super::validate(reviewer)?;
    super::validate(worker)?;
    if reviewer == worker {
        return Err(invalid());
    }
    let mut remaining = Vec::new();
    let mut other = Vec::new();
    let mut platform = Vec::new();
    super::install_remaining(&mut remaining, reviewer)?;
    super::install_other(&mut other, reviewer)?;
    super::install_platform(&mut platform, reviewer)?;
    let remaining = std::str::from_utf8(&remaining).map_err(|_| invalid())?;
    let other = std::str::from_utf8(&other).map_err(|_| invalid())?;
    let platform = std::str::from_utf8(&platform).map_err(|_| invalid())?;
    let review_actor = actor(remaining, "review")?;
    let other_actor = actor(other, "other")?;
    let document_target = document(other)?;
    let account_kind = if accounts { ",'account'" } else { "" };
    let account_actor = if accounts {
        super::super::removal_account::REVIEW
    } else {
        ""
    };

    writeln!(
        out,
        r#"
select (case when exists(select from pg_roles r where r.rolname='{worker}' and r.rolcanlogin
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and has_table_privilege('{reviewer}','private.deletion_plans','INSERT') is false
 and has_column_privilege('{reviewer}','private.deletion_plans','snapshot','INSERT')
 and not has_column_privilege(r.oid,'private.deletion_plans','snapshot','INSERT')
 and has_table_privilege('{reviewer}','private.deletion_document_target','SELECT')
 and has_table_privilege('{reviewer}','private.deletion_visible_room','SELECT')
 and not has_table_privilege(r.oid,'auth.users','DELETE'))
 then '{worker}' else '' end)::regrole;
create or replace view private.deletion_execution_context with(security_barrier=true) as
 select p.id,o.kind,o.target_id target,o.applied,o.authorization_context->>'room_id' room_id,o.scope,
 exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=p.id and u.role in ('admin','owner') and r.permission='users.manage') as admin
 from private.deletion_operations o join public.profiles p on p.id=o.actor_id and p.active
 where session_user='{worker}'::name and current_user=session_user and auth.uid()=p.id
 and current_setting('request.path',true)='/rpc/deletion_execution'
 and o.id=nullif(current_setting('luminovia.removal_operation',true),'')::uuid
 and o.kind in ('course_run','job','organisation','organisation_contact','course_template',
 'personal_event','availability','global_event','topic','announcement','course_session','wiki_page',
 'forum_thread','forum_post','chat_room','message','resource_comment','course_review','contract',
 'invoice','building_block','saved_job_view','document','assignment'{account_kind})
 and ((o.status in ('pending','failed') and exists(select from private.deletion_plans plan
 where plan.id=o.plan_id and plan.actor_id=p.id and plan.kind=o.kind and plan.target_id=o.target_id
 and plan.snapshot->'scope'=o.scope and plan.snapshot->'blockers'='[]'::jsonb))
 or (o.applied and o.status='completed'))
 and exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in
 ('admin','owner','management','lecturer','senior_lecturer','client'));
revoke all on private.deletion_execution_context from public,anon,authenticated,service_role,"{worker}","{reviewer}";

{review_actor}
 union all
 select e.id,e.target,e.kind,e.admin from private.deletion_execution_context e
 where not e.applied and e.kind=current_setting('luminovia.review_kind',true)
 and e.target=nullif(current_setting('luminovia.review_id',true),'')::uuid
 union all
 select e.id,e.room_id::uuid,'chat_room',e.admin from private.deletion_execution_context e
 where e.applied and e.kind='message' and current_setting('luminovia.review_kind',true)='chat_room'
 and e.room_id=current_setting('luminovia.review_id',true);

{other_actor}
 union all
 select e.id,e.target,e.kind from private.deletion_execution_context e
 join private.deletion_operations op on op.id=nullif(current_setting('luminovia.removal_operation',true),'')::uuid
 and op.actor_id=e.id and op.kind=e.kind and op.target_id=e.target
 join public.documents d on d.id=e.target
 where not e.applied and e.kind='document' and d.deleted_at is not null
 and e.kind=current_setting('luminovia.deletion_review_kind',true)
 and e.target=nullif(current_setting('luminovia.deletion_review_target',true),'')::uuid
 and ((op.authority='owner' and d.owner_id=e.id) or (op.authority='admin' and e.admin))
 and not exists(select from private.deletion_operations other_op where other_op.id<>op.id
 and ((other_op.kind='document' and other_op.target_id=d.id)
 or (other_op.status<>'completed' and (
 (other_op.kind='account' and other_op.target_id in(d.owner_id,d.uploaded_by))
 or (other_op.kind='job' and other_op.target_id=d.job_id)
 or (other_op.kind='chat_room' and other_op.target_id=d.room_id)
 or exists(select from jsonb_array_elements(other_op.objects) entry
 join public.document_versions v on v.object_path=entry->>'path' where v.document_id=d.id)))))
{account_actor};
-- The manifest independently verifies both storage fences for each current
-- version against this exact operation before allowing any object removal.

{document_target}

grant select on private.deletion_visible_room,private.deletion_block_label,
 private.deletion_document_target,private.deletion_keys_saved_job_views,
 private.deletion_keys_wiki_pages,private.deletion_keys_wiki_revisions,
 private.deletion_keys_forum_threads,private.deletion_keys_forum_posts,
 private.deletion_keys_forum_subscriptions,private.deletion_keys_forum_reports,
 private.deletion_keys_forum_post_revisions to "{worker}";
"#
    )?;
    digests(out, platform, reviewer, worker, false, accounts)?;
    digests(out, other, reviewer, worker, true, accounts)
}

// Reuse the two reviewed catalogue inventories, including their key exclusions.
// Emit no source-table grants, account commands, lock statements or conditional
// role changes. The worker may see a relation's digest projection only if that
// exact relation appears in this actor's still-pending, confirmed manifest.
fn digests(
    out: &mut impl Write,
    sql: &str,
    reviewer: &str,
    worker: &str,
    document: bool,
    accounts: bool,
) -> io::Result<()> {
    let start = "with roots as (select unnest(array[";
    let cte = section(sql, start, "select format('grant select(%s)")?;
    if cte.contains(';') || !cte.contains("projections as (") {
        return Err(invalid());
    }
    let family = if document { "other_digest" } else { "digest" };
    let gate = if document && accounts {
        "((e.kind=''document'' and exists(select from private.deletion_document_target d where d.id=e.target))
         or (e.kind=''account'' and exists(select from private.deletion_account_target t where t.id=e.target)))"
    } else if document {
        "e.kind=''document'' and exists(select from private.deletion_document_target d where d.id=e.target)"
    } else {
        "e.kind not in (''document'',''account'')"
    };
    // No account-only key or audit projection is part of document removal.
    let subset = if document && !accounts {
        "and t.id::regclass::text in ('public.documents','public.document_versions',
 'public.profile_avatars','private.document_organisation','private.qualification_evidence',
 'private.qualification_events','private.course_submissions','private.course_exam_results',
 'private.course_resources','private.course_assignment_attempts','private.course_assignment_reviews',
 'public.notifications','private.notification_email_outbox','private.customer_order_receipts')"
    } else {
        ""
    };
    let reviewer_gate = section(
        sql,
        "md5(to_jsonb(row_data)::text) review_hash from %s row_data\n where ",
        "',t.id,p.cols,t.id::regclass,",
    )?;
    if !reviewer_gate.starts_with("session_user=%L::name and current_user=session_user and ")
        || reviewer_gate.contains(';')
    {
        return Err(invalid());
    }
    writeln!(
        out,
        r#"
{start}{cte}
select format('create or replace view private.deletion_{family}_%s with (security_barrier=true) as
 select %s,md5(to_jsonb(row_data)::text) review_hash from %s row_data
 where ({reviewer_gate}) or exists(select from private.deletion_execution_context e
 where not e.applied and {gate}
 and e.scope @> jsonb_build_array(jsonb_build_object(''table'',%L::text)))',
 t.id,p.cols,t.id::regclass,'{reviewer}',t.id::regclass::text),
 format('revoke all on private.deletion_{family}_%s from public,anon,authenticated,service_role',t.id),
 format('grant select on private.deletion_{family}_%s to %I',t.id,'{worker}')
 from roots t join projections p on p.id=t.id
 where has_table_privilege('{reviewer}',format('private.deletion_{family}_%s',t.id),'SELECT')
 and not has_table_privilege('{worker}',t.id,'SELECT') {subset}
 order by t.id
 \gexec"#
    )
}
