//! The native policy may examine only the actual recipient pool of the active
//! command. These views are unavailable to API roles outside the writer session.
use luminovia_backend::invoice_repository::notice_policy::{
    LearningPreference, calendar_signature,
};
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let views = [
        (
            "selected",
            r#"select person.user_id,
           current_setting('luminovia.filter_kind',true) as kind,
           nullif(current_setting('luminovia.filter_resource',true),'')::uuid as resource_id
          from unnest(string_to_array(current_setting('luminovia.filter_selected',true),',')::uuid[]) person(user_id)
          where current_user='authenticated' and current_setting('request.method',true)='POST'
          and current_setting('luminovia.filter_stage',true)='insert'
          and current_setting('luminovia.filter_origin',true)='published'
          and current_setting('luminovia.filter_kind',true) in ('job_matching','job_reopened','course_offer_published')
          and nullif(current_setting('luminovia.filter_resource',true),'')::uuid=nullif(current_setting('luminovia.published_job',true),'')::uuid
          and nullif(current_setting('luminovia.filter_resource',true),'')::uuid in(select job_id from private.notification_published_jobs)"#,
        ),
        (
            "context",
            r#"select current_setting('luminovia.filter_origin',true) as origin,
          current_setting('luminovia.filter_kind',true) as kind,
          nullif(current_setting('luminovia.filter_resource',true),'')::uuid as resource_id,
          string_to_array(current_setting('luminovia.filter_targets',true),',')::uuid[] as targets
          where current_user='authenticated' and current_setting('request.method',true)='POST'
          and current_setting('luminovia.filter_stage',true)='select'"#,
        ),
        (
            "chat",
            r#"select p.user_id,p.chat as enabled,m.muted,m.explicit_mention
            from private.np_context a cross join private.chat_write_notification_targets m
            join private.notification_preferences p on p.user_id=m.user_id
            where a.origin='chat' and a.kind='chat_message'
              and a.resource_id in(select id from private.chat_write_authored_message)
              and (not m.muted or m.explicit_mention)"#,
        ),
        (
            "forum",
            r#"select p.user_id,p.forum as enabled from private.np_context a
            join private.forum_recipients r on r.thread_id=a.resource_id
            join private.notification_preferences p on p.user_id=r.user_id
            where a.origin='forum' and a.kind='forum_reply'"#,
        ),
        (
            "job",
            r#"select j.id,j.status,j.claim_deadline,j.created_by,j.capacity,j.requires_contract,
           r.id as course_run_id,j.company_internal,r.own_lecturers_only,r.organisation_id,r.teaching_language,
           j.delivery_type,j.rate_unit,j.time_zone,j.amount,j.total_amount,j.currency,
           o.pricing_mode,o.gross_amount,o.gross_total_amount,o.regular_percent,o.senior_percent,
           o.platform_percent_override,o.platform_share_fixed_total,o.platform_share_per_teaching_day,o.training_components,
           p.state as audience_state,p.audience,p.selection_ends_at,a.origin,a.targets,a.kind
          from private.np_context a join public.jobs j on j.id=a.resource_id
          left join public.course_runs r on r.id=j.course_run_id
          left join private.job_commission_offers o on o.job_id=j.id and a.kind<>'course_offer_published'
          left join private.job_publication_plans p on p.job_id=j.id
          where (a.kind='job_reopened' and (
            (a.origin='lifecycle' and j.id in(select id from private.lifecycle_offer))
            or (a.origin='release' and j.id in(select job_id from private.release_target))))
            or (a.kind in ('job_matching','job_reopened','course_offer_published') and a.origin='published'
               and j.id=nullif(current_setting('luminovia.published_job',true),'')::uuid
               and j.id in(select job_id from private.notification_published_jobs))"#,
        ),
        (
            "slots",
            r#"select s.id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode
          from private.np_job j join public.job_sessions s on s.job_id=j.id
          left join public.course_sessions c on c.id=s.course_session_id and c.course_run_id=j.course_run_id
          left join private.training_course_delivery d on d.course_run_id=c.course_run_id
          left join private.training_session_delivery o on o.course_session_id=c.id"#,
        ),
        (
            "confirmed",
            "select lecturer_id from public.job_claims where job_id in(select id from private.np_job) and status='confirmed'",
        ),
        (
            "subjects",
            "select topic_id from public.job_requirements where job_id in(select id from private.np_job)",
        ),
        (
            "people",
            r#"with recursive ancestry(job_id) as (
          select id from private.np_job union
          select c.job_id from ancestry a join private.emergency_assignment_days e on e.job_id=a.job_id
          join public.job_claims c on c.id=e.source_claim_id
        ), companies as (
          select organisation_id from private.reader_job_links where job_id in(select id from private.np_job)
          union select organisation_id from private.client_course_requests where job_id in(select job_id from ancestry)
        )
        select p.id,n.job_updates,
          exists(select from public.user_roles where user_id=p.id and role='senior_lecturer') as senior,
          exists(select from private.lecturer_takeover_exemptions where lecturer_id=p.id) as exempt,
          exists(select from private.company_lecturers where lecturer_id=p.id and organisation_id=j.organisation_id) as member,
          exists(select from private.course_json_staffing_context x where x.transaction_id=pg_current_xact_id_if_assigned()
            and x.course_run_id=j.course_run_id and x.lecturer_id=p.id) as direct,
          exists(select from private.company_lecturer_blocks b where b.lecturer_id=p.id and b.blocked
            and b.organisation_id in(select organisation_id from companies)) as blocked,
          exists(select from private.job_publication_invitees i where i.lecturer_id=p.id and i.job_id=j.id and i.cancelled_at is null) as invited,
          c.mode,c.percent,c.daily_rate,c.currency,j.teaching_language,m.teaching_languages as languages,
          q.teaching_languages as required,q.qualification_topics::text[] as qualifications,q.document_evidence_required as evidence,
          (n.job_updates and j.kind<>'course_offer_published' and exists(
            select from public.documents d join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id
            where d.owner_id=p.id and d.kind='cv' and d.scope='personal' and d.deleted_at is null
              and d.status='clean' and v.status='clean')) as cv
          from private.np_job j cross join public.profiles p
          join private.notification_preferences n on n.user_id=p.id
          left join private.lecturer_compensation c on c.user_id=p.id and n.job_updates and j.kind<>'course_offer_published'
          left join private.lecturer_matching_preferences m on m.user_id=p.id
          left join private.job_matching_requirements q on q.job_id=j.id
          where p.active and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))
          and (j.origin='published' or p.id=any(j.targets)) and (j.origin<>'lifecycle' or exists(
            select from public.job_claims c where c.job_id=j.id and c.lecturer_id=p.id and c.status='cancelled'))"#,
        ),
        (
            "credentials",
            r#"select t.user_id,t.topic_id,t.verified,t.valid_until,
          exists(select from private.qualification_states s join private.qualification_events a on a.user_id=s.user_id and a.topic_id=s.topic_id
            and a.version=s.version and a.evidence_id=s.evidence_id and a.action='attest' and a.verified and a.basis='document_evidence'
            join private.qualification_evidence e on e.id=s.evidence_id and e.withdrawn_at is null
            join public.document_versions v on v.id=e.document_version_id and v.status='clean' and v.sha256=e.sha256
            join public.documents d on d.id=v.document_id and d.deleted_at is null and d.owner_id=t.user_id and d.kind='certificate' and d.scope='personal'
            where s.user_id=t.user_id and s.topic_id=t.topic_id) as evidence
          from public.lecturer_topics t where t.user_id in(select id from private.np_people where job_updates)"#,
        ),
        (
            "contracts",
            r#"select id,user_id,parent_contract_id,version,status,effective_from,expires_at,revoked_at
          from public.contracts where user_id in(select id from private.np_people where job_updates and cv and not exempt)
          and exists(select from private.np_job where kind<>'course_offer_published')"#,
        ),
    ];
    for (name, query) in views {
        install_view(out, login, name, query)?;
    }
    let calendar = calendar_signature();
    // Exact query guard: expose ordering alone, never event timestamps.
    install_view(
        out,
        login,
        "calendar_edges",
        &format!(
            r#"
        with slots as materialized (
          select starts_at,ends_at from private.np_slots
          where exists(select from private.np_job where kind<>'course_offer_published')
        ), requested as (
          select nullif(current_setting('luminovia.notice_start',true),'')::timestamptz lo,
                 nullif(current_setting('luminovia.notice_end',true),'')::timestamptz hi
        ), bounds as materialized (
          select lo,hi from requested
          where exists(select from slots where starts_at=lo)
            and exists(select from slots where ends_at=hi)
            and not exists(select from slots where starts_at<lo or ends_at>hi)
        ), people as materialized (
          select id from private.np_people where job_updates
        ), spans as (
          select null::uuid user_id,starts_at,ends_at from slots cross join bounds
          union all
          select a.lecturer_id,a.starts_at,a.ends_at from public.assignment_sessions a
          join people p on p.id=a.lecturer_id cross join bounds b
          where a.released_at is null and a.starts_at<b.hi and a.ends_at>b.lo
          union all
          select e.user_id,e.starts_at,e.ends_at from public.personal_events e
          join people p on p.id=e.user_id cross join bounds b
          where e.starts_at<b.hi and e.ends_at>b.lo
          union all
          select a.user_id,a.starts_at,a.ends_at from public.lecturer_availability a
          join people p on p.id=a.user_id cross join bounds b
          where a.kind='unavailable' and a.starts_at<b.hi and a.ends_at>b.lo
        )
        select s.user_id,e.opening,e.boundary_at from spans s
        cross join lateral (values (true,s.starts_at),(false,s.ends_at)) e(opening,boundary_at)
        where current_query() collate "C"=$edges${calendar}$edges$"#
        ),
    )?;
    for preference in LearningPreference::ALL {
        let column = preference.column();
        let kinds = kind_list(preference.kinds().iter().copied());
        let query = format!("select p.user_id,p.{column} as enabled
            from private.np_context a join private.learning_notice_recipients r on r.resource_id=a.resource_id and r.kind=a.kind
            join private.notification_preferences p on p.user_id=r.user_id
            where a.origin='learning' and a.kind in ({kinds})");
        install_view(out, login, &format!("learning_{column}"), &query)?;
    }
    hooks(out, login)
}

fn install_view(out: &mut impl Write, login: &str, name: &str, query: &str) -> io::Result<()> {
    writeln!(
        out,
        "create or replace view private.np_{name} with(security_barrier=true) as
        select * from ({query}) facts where session_user='{login}'::name;
        revoke all on private.np_{name} from public,anon,authenticated,service_role;
        grant select on private.np_{name} to authenticated;"
    )
}

fn kind_list(kinds: impl Iterator<Item = &'static str>) -> String {
    kinds
        .map(|kind| format!("'{kind}'"))
        .collect::<Vec<_>>()
        .join(",")
}

// A skipped BEFORE trigger must not be able to turn an opted-out insert into
// a conflict update. Only exact prefiltered users and resources opt out here.
fn hooks(out: &mut impl Write, login: &str) -> io::Result<()> {
    let relay = super::notification_create::relay_insert();
    let jobs="((current_setting('luminovia.filter_origin',true) in ('lifecycle','release') and new.kind='job_reopened')
      or (current_setting('luminovia.filter_origin',true)='published'
          and new.kind in ('job_matching','job_reopened') and new.resource_id::text=current_setting('luminovia.published_job',true)))";
    let learning = kind_list(
        LearningPreference::ALL
            .into_iter()
            .flat_map(|p| p.kinds().iter().copied()),
    );
    let optional = format!(
        "({jobs}
      or (current_setting('luminovia.filter_origin',true)='chat' and new.kind='chat_message')
      or (current_setting('luminovia.filter_origin',true)='forum' and new.kind='forum_reply')
      or (current_setting('luminovia.filter_origin',true)='learning' and new.kind in
        ({learning})))"
    );
    for (name,func,condition,reminders) in [
        ("filter_optional_notification","filter_optional_notification",optional.as_str(),
        "(current_setting('request.path',true)='/rpc/refresh_my_notifications' and new.user_id=auth.uid()
        and new.kind in ('task_due','session_reminder','qualification_expiring','contract_expiring')) or "),
        ("notifications_filter_ineligible_job_notice","filter_ineligible_job_notice",jobs,"")
    ]{
        let shape=format!("CREATE TRIGGER {name} BEFORE INSERT ON public.notifications FOR EACH ROW");
        writeln!(out,r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.notifications'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger') in ('Luminovia Rust channel split v1','Luminovia Rust notice policy v1')
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} before insert on public.notifications for each row
 when (not coalesce({relay} or session_user='{login}'::name and current_user='authenticated'
   and current_setting('request.method',true)='POST' and pg_trigger_depth()=0 and
    ({reminders}(current_setting('luminovia.filter_stage',true)='insert' and {condition}
      and new.kind=current_setting('luminovia.filter_kind',true)
      and new.resource_id::text=current_setting('luminovia.filter_resource',true)
      and new.user_id::text=any(string_to_array(current_setting('luminovia.filter_selected',true),',')))),false))
 execute function private.{func}();
comment on trigger {name} on public.notifications is 'Luminovia Rust notice policy v1';"#)?;
    }
    Ok(())
}
