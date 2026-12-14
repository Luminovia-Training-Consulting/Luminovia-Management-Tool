//! Scoped account settings and white-label facts. Licence and actor checks
//! are independent of identifiers provided through the HTTP API.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "academy_personal_actor",
        r#"select a.id from private.academy_actor a join auth.users u on u.id=a.id
 where u.email_confirmed_at is not null and nullif(u.email,'') is not null
 and (current_setting('request.path',true)='/rpc/academy_personal_settings'
      or (current_setting('request.path',true) in ('/rpc/academy_save_display_name','/rpc/academy_save_appearance')
          and statement_timestamp()<a.expires_at))"#,
    ),
    Projection::new(
        "academy_personal_current",
        r#"select p.display_name,p.locale,u.theme,u.version from private.academy_personal_actor a
 join public.profiles p on p.id=a.id left join private.account_ui_preferences u on u.user_id=p.id"#,
    ),
    Projection::new(
        "academy_exam_target",
        r#"select r.id,a.id actor_id from private.academy_actor a join public.course_runs r
   on r.id=nullif(current_setting('luminovia.academy_exam_course',true),'')::uuid and r.archived_at is null
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join private.course_exam_settings e on e.run_id=r.id and e.required
 where current_setting('request.path',true)='/rpc/academy_student_exam_pdf_options'
 and statement_timestamp()<a.expires_at
 and not exists(select from private.installation_verified_licence v join private.academy_course_access x using(installation_id)
    where x.release_commit=v.terms->>'release_commit' and v.terms->'modules'='["lms-standard"]'::jsonb)
 and (a.courses or (a.client and exists(select from public.client_organisation_memberships m
      where m.organisation_id=o.id and m.user_id=a.id and m.removed_at is null))
   or (a.teacher and not exists(select from private.company_lecturer_blocks b
       where b.organisation_id=o.id and b.lecturer_id=a.id and b.blocked)
       and exists(select from private.academy_course_instructors i
       join public.job_claims c on c.id=i.claim_id and c.lecturer_id=a.id and c.status='confirmed'
       join public.jobs j on j.id=c.job_id and j.course_run_id=r.id
       where i.course_id=r.id and i.instructor_id=a.id and i.released_at is null)))"#,
    ),
    Projection::new(
        "academy_exam_candidates",
        r#"select v.id,v.original_name name,v.version,v.created_at from private.academy_exam_target a
 join public.document_versions v on v.uploaded_by=a.actor_id
 join public.documents d on d.id=v.document_id
 where v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$' and nullif(btrim(v.scanner_version),'') is not null
 and v.mime_type='application/pdf' and d.scope='personal' and d.kind='material' and d.deleted_at is null
 and d.owner_id=a.actor_id and d.uploaded_by=a.actor_id
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and not exists(select from private.support_attachments x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id)
 and not exists(select from private.academy_course_material_intake x where x.version_id=v.id
   and (x.run_id<>a.id or x.purpose in ('exam_staff','attendance_evidence')))
 and not exists(select from private.course_resources r join public.document_versions q on q.id=r.version_id
   where q.document_id=d.id and r.removed_at is null)
 and not exists(select from private.course_exam_documents e join public.document_versions q on q.id=e.version_id
   where q.document_id=d.id and (e.run_id<>a.id or e.audience<>'students'))
 and not exists(select from private.course_exam_documents e
   where e.run_id=a.id and e.version_id=v.id and e.removed_at is null)"#,
    ),
    Projection::new(
        "academy_support_actor",
        r#"select a.id,i.installation_id,i.edition,lower(u.email) email,
 permission.local_admin,
 coalesce(v.terms->>'release_commit'=x.release_commit and statement_timestamp()>=v.starts_at
   and statement_timestamp()<v.expires_at,false) licensed,
 v.terms->>'release_commit' release,not exists(select from public.user_roles where user_id=a.id)
   and (u.banned_until is null or u.banned_until<=statement_timestamp()) recipient,
 nullif(current_setting('luminovia.support_grant',true),'')::uuid grant_id
 from private.reader_identity a join auth.users u on u.id=a.id and u.email_confirmed_at is not null
 cross join private.installation_identity i
 left join private.installation_verified_licence v using(installation_id)
 left join private.academy_course_access x using(installation_id)
 cross join lateral (select exists(select from public.user_roles r join public.role_permissions p using(role)
    where r.user_id=a.id and r.role='admin' and p.permission='courses.manage') as local_admin) permission
 where i.singleton and i.edition<>'internal'
 and current_setting('request.path',true)='/rpc/academy_support_access'
 and (permission.local_admin or (u.email is not null and (u.banned_until is null or u.banned_until<=statement_timestamp())
      and not exists(select from public.user_roles where user_id=a.id)))"#,
    ),
    Projection::new(
        "academy_support_recipient_lookup",
        r#"select p.id,lower(u.email) email from public.profiles p join auth.users u
 on u.id=p.id and u.email_confirmed_at is not null
 cross join private.academy_support_actor a
 where a.local_admin and a.licensed and p.id<>a.id and p.active
 and not exists(select from public.user_roles r where r.user_id=p.id)
 and (u.banned_until is null or u.banned_until<=statement_timestamp())
 and lower(u.email)=current_setting('luminovia.support_recipient',true)
 and current_setting('luminovia.support_action',true)='grant'"#,
    ),
    Projection::new(
        "academy_support_visible",
        r#"select g.* from private.academy_support_grants g join private.academy_support_actor a using(installation_id)
 where (a.local_admin or (g.grantee_id=a.id and g.grantee_email=a.email))
 and (current_setting('luminovia.support_action',true)='list' or g.id=a.grant_id)"#,
    ),
    Projection::new(
        "academy_support_audit_reads",
        r#"select r.id,r.actor_id,r.accessed_at from private.academy_support_reads r
 join private.academy_support_visible g on g.id=r.grant_id where current_setting('luminovia.support_action',true)='audit'"#,
    ),
    Projection::new(
        "academy_support_course_facts",
        r#"select c.id,c.published
 from public.course_runs c cross join private.academy_support_actor a
 where c.id=nullif(current_setting('luminovia.support_course',true),'')::uuid and a.licensed and (
   (a.local_admin and current_setting('luminovia.support_action',true)='grant')
   or (a.recipient and current_setting('luminovia.support_action',true)='read' and exists(
     select from private.academy_support_visible g where g.course_id=c.id and g.scope='course'
       and g.grantee_id=a.id and g.grantee_email=a.email and g.revoked_at is null and g.expires_at>statement_timestamp())))"#,
    ),
    Projection::new(
        "academy_support_sessions",
        r#"select s.id from private.academy_support_course_facts c join public.course_sessions s on s.course_run_id=c.id
 where current_setting('luminovia.support_action',true)='read'"#,
    ),
    Projection::new(
        "academy_brand_admin",
        r#"select a.id,i.installation_id,i.edition from private.academy_actor a
 cross join private.installation_identity i where i.singleton and a.admin and a.operational
 and statement_timestamp()<a.expires_at and current_setting('request.path',true) in (
  '/rpc/save_academy_white_label','/rpc/clear_academy_public_logo','/rpc/clear_academy_pwa_icon')"#,
    ),
    Projection::new(
        "academy_customer_subject",
        r#"select o.id from public.organisations o cross join private.reader_installation i
 where i.edition='internal' and o.archived_at is null
 and exists(select from private.reader_roles where role in ('admin','owner'))
 and o.id=nullif(current_setting('luminovia.academy_customer_org',true),'')::uuid
 and current_setting('request.path',true)='/rpc/academy_customer_setup'"#,
    ),
    Projection::new(
        "academy_customer_contact",
        r#"select exists(select from public.client_organisation_memberships m
 join public.profiles p on p.id=m.user_id and p.active
 join public.user_roles r on r.user_id=p.id and r.role='client'
 join auth.users u on u.id=p.id where m.organisation_id=o.id and m.removed_at is null
 and lower(u.email)=lower(current_setting('luminovia.academy_customer_email',true))) available
 from private.academy_customer_subject o"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
       "academy_personal_write_",
       "current_setting('request.path',true) in ('/rpc/academy_save_display_name','/rpc/academy_save_appearance') and exists(select from private.academy_personal_actor)",
       &[
          ("installation","installation_id","private.installation_identity","singleton and edition<>'internal'","select,update(installation_id)"),
          ("account","id,display_name,locale","public.profiles","id=auth.uid() and active","select,update(display_name,locale)"),
          ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
          ("ui","user_id,theme,version,updated_at","private.account_ui_preferences",
           "user_id=auth.uid() and current_setting('request.path',true)='/rpc/academy_save_appearance'",
           "select,insert(user_id),update(theme,version,updated_at)"),
       ],
    )?;
    c.install(
       "academy_support_lock_",
       "exists(select from private.academy_support_actor)",
       &[
          ("installation","installation_id","private.installation_identity",
           "installation_id in(select installation_id from private.academy_support_actor where licensed)
            and current_setting('luminovia.support_action',true) in ('read','grant')","select,update(installation_id)"),
          ("profile","id","public.profiles","id=auth.uid() and active and
            exists(select from private.academy_support_actor where local_admin)","select,update(id)"),
          ("roles","role","public.user_roles","user_id=auth.uid() and
            exists(select from private.academy_support_actor where local_admin)","select,update(role)"),
          ("grant","id,grantee_id,grantee_email,granted_by,scope,course_id,purpose,duration_minutes,granted_at,expires_at,revoked_at,revoked_by",
           "private.academy_support_grants",
           "id in(select id from private.academy_support_visible) and (current_setting('luminovia.support_action',true)='audit'
            or (current_setting('luminovia.support_action',true)='read' and grantee_id=auth.uid()))",
           "select,update(id)"),
       ],
    )?;
    c.install(
       "academy_support_mutate_",
       "exists(select from private.academy_support_actor where local_admin)",
       &[
          ("issue","id,installation_id,grantee_id,grantee_email,granted_by,scope,course_id,purpose,duration_minutes,granted_at,expires_at",
           "private.academy_support_grants",
           "current_setting('luminovia.support_action',true)='grant' and granted_by=auth.uid()
            and (installation_id,id) in(select installation_id,grant_id from private.academy_support_actor where licensed)
            and (grantee_id,grantee_email) in(select id,email from private.academy_support_recipient_lookup)
            and ((scope='installation' and course_id is null) or (scope='course' and course_id in(select id from private.academy_support_course_facts)))",
           "insert"),
          ("revoke","id,revoked_at,revoked_by","private.academy_support_grants",
           "current_setting('luminovia.support_action',true)='revoke' and id in(select id from private.academy_support_visible)",
           "select,update(revoked_at,revoked_by)"),
       ],
    )?;
    c.install(
       "academy_support_record_",
       "current_setting('luminovia.support_action',true)='read' and exists(select from private.academy_support_actor where recipient and licensed)",
       &[
          ("read","grant_id,actor_id,accessed_at","private.academy_support_reads",
           "actor_id=auth.uid() and grant_id in(select id from private.academy_support_visible
             where grantee_id=auth.uid() and revoked_at is null and expires_at>statement_timestamp())","insert"),
       ],
    )?;
    c.install(
       "academy_brand_mutate_",
       "exists(select from private.academy_brand_admin)",
       &[
          ("installation","installation_id","private.installation_identity",
           "singleton and edition<>'internal'","select,update(installation_id)"),
          ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
          ("name","version,name,short_name,theme_color","private.academy_public_branding",
           "singleton and current_setting('request.path',true)='/rpc/save_academy_white_label'",
           "select,update(version,name,short_name,theme_color)"),
          ("links","version,support_url,privacy_url,legal_url,terms_url","private.academy_public_brand_links",
           "singleton and current_setting('request.path',true)='/rpc/save_academy_white_label'",
           "select,update(version,support_url,privacy_url,legal_url,terms_url)"),
          ("logo","version,png,scanner","private.academy_public_logo",
           "singleton and current_setting('request.path',true)='/rpc/clear_academy_public_logo'",
           "select(version),update(version,png,scanner)"),
          ("icon","version,icon_192,icon_512,maskable_512,scanners","private.academy_pwa_icon",
           "singleton and current_setting('request.path',true)='/rpc/clear_academy_pwa_icon'",
           "select(version),update(version,icon_192,icon_512,maskable_512,scanners)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and (
              (current_setting('request.path',true)='/rpc/save_academy_white_label' and (
                (action='academy.white_label.changed' and resource_id in(select installation_id from private.academy_brand_admin))
                or (action in ('academy.branding.changed','academy.brand_links.changed') and resource_id is null)))
              or (current_setting('request.path',true)='/rpc/clear_academy_public_logo' and action='academy.logo.changed' and resource_id is null)
              or (current_setting('request.path',true)='/rpc/clear_academy_pwa_icon' and action='academy.pwa_icon.changed' and resource_id is null))","insert"),
       ],
    )?;
    c.install(
       "academy_customer_mutate_",
       "exists(select from private.academy_customer_subject)",
       &[
          ("organisation","id","public.organisations","id in(select id from private.academy_customer_subject)","select,update(id)"),
          ("settings","organisation_id,revision,settings","private.academy_customer_settings",
           "organisation_id in(select id from private.academy_customer_subject)",
           "select,insert(organisation_id,revision,settings),update(revision,settings)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action='academy.white_label.changed' and resource_id in(select id from private.academy_customer_subject)","insert"),
       ],
    )
}
