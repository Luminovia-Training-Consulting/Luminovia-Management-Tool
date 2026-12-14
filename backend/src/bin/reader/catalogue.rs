//! Account, company and course record facts. The target key and actor are
//! derived separately to keep the actor stable across nested writes.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "catalogue_actor",
        r#"select a.id,a.manager jobs,i.enabled lms,
 exists(select from private.reader_grants where permission='users.manage') users,
 exists(select from private.reader_grants where permission='users.roles.manage') roles,
 exists(select from private.reader_grants where permission='qualifications.verify') verify,
 exists(select from private.reader_grants where permission='organisations.manage') companies,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_roles where role='admin') admin,
 exists(select from private.reader_roles where role='management') management,
 exists(select from private.reader_roles where role='owner') owner,
 nullif(current_setting('luminovia.catalogue_id',true),'')::uuid target
 from private.market_actor a cross join private.reader_installation i where i.edition='internal'"#,
    ),
    Projection::new(
        "company_directory",
        r#"select o.id,o.name,o.country,o.time_zone,o.industry,o.city,o.tags,o.archived_at
 from public.organisations o where current_setting('request.path',true)='/rpc/organisation_directory'
 and exists(select from private.reader_identity where operational)
 and (exists(select from private.reader_grants where permission='organisations.manage')
 or exists(select from private.delivery_scope s join private.reader_customer_runs r on r.id=s.id
   where s.organisation_id=o.id and (s.manager or s.client or s.teacher or s.learner))
 or exists(select from public.course_runs r join private.reader_customer_runs released on released.id=r.id
   where r.organisation_id=o.id and (exists(select from private.reader_grants where permission='courses.manage')
     or exists(select from private.reader_lms_clients x where x.organisation_id=o.id))))"#,
    ),
    Projection::new(
        "company_directory_memberships",
        r#"select m.user_id,m.organisation_id from public.client_organisation_memberships m
 join private.reader_identity a on a.operational
 where current_setting('request.path',true)='/rpc/organisation_directory' and m.removed_at is null
 and (a.id=m.user_id or exists(select from private.reader_grants where permission='users.roles.manage'))"#,
    ),
    Projection::new(
        "company_directory_contacts",
        r#"select c.id,c.organisation_id,c.name,c.position,c.email,c.phone,c.notes,c.archived_at
 from public.organisation_contacts c where current_setting('request.path',true)='/rpc/organisation_directory'
 and exists(select from private.reader_grants where permission='organisations.manage')"#,
    ),
    Projection::new(
        "company_directory_notes",
        r#"select organisation_id,private_notes from public.organisation_private_details
 where current_setting('request.path',true)='/rpc/organisation_directory'
 and exists(select from private.reader_grants where permission='organisations.manage')"#,
    ),
    Projection::new(
        "catalogue_people",
        r#"select p.id,p.display_name,p.locale,p.time_zone,p.active
 from public.profiles p join private.catalogue_actor a on a.target=p.id and p.id<>a.id
 where a.roles and (a.users or a.verify)"#,
    ),
    Projection::new(
        "catalogue_roles",
        r#"select r.role from public.user_roles r join private.catalogue_people p on p.id=r.user_id"#,
    ),
    Projection::new(
        "catalogue_topics",
        r#"select topic_id,verified from public.lecturer_topics t join private.catalogue_people p on p.id=t.user_id
 where (select verify from private.catalogue_actor)"#,
    ),
    Projection::new(
        "catalogue_company",
        r#"select c.id,c.name,c.country,c.time_zone,c.industry,c.city,c.tags,c.archived_at,n.private_notes
 from public.organisations c join private.catalogue_actor a on a.target=c.id and a.companies
 left join public.organisation_private_details n on n.organisation_id=c.id"#,
    ),
    Projection::new(
        "catalogue_visibility",
        r#"select d.lead_hours as default_hours,p.mode,p.lead_hours,p.revision
 from private.catalogue_company c cross join private.assignment_customer_policy d
 left join private.organisation_assignment_customer_policies p on p.organisation_id=c.id
 where c.archived_at is null and (select jobs from private.catalogue_actor)"#,
    ),
    Projection::new(
        "catalogue_licence",
        r#"select o.id,p.enabled,p.activation,p.self_service,p.version,a.companies and (a.admin or a.management) as staff
 from private.catalogue_actor a join public.organisations o on o.id=a.target and o.archived_at is null
 left join private.company_premium_settings p on p.organisation_id=o.id
 where a.lms and ((a.companies and (a.admin or a.management)) or
 (exists(select from private.dashboard_memberships m where m.organisation_id=o.id)
 and not exists(select from private.dashboard_memberships other where other.organisation_id<>o.id)))"#,
    ),
    Projection::new(
        "takeover_people",
        r#"select p.id,exists(select from private.lecturer_takeover_exemptions e where e.lecturer_id=p.id) exempt
 from private.catalogue_actor a join public.profiles p on p.id=a.target and p.active where (a.admin or a.owner) and
 exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "takeover_companies",
        r#"select o.id,exists(select from private.organisation_takeover_exemptions e where e.organisation_id=o.id) exempt
 from private.catalogue_actor a join public.organisations o on o.id=a.target and o.archived_at is null where a.admin or a.owner"#,
    ),
    Projection::new(
        "other_active_admin",
        r#"select exists(select from public.user_roles u join public.profiles p on p.id=u.user_id and p.active
 where u.role in ('admin','owner') and u.user_id<>a.target) available from private.catalogue_actor a where a.roles"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("table_input_","current_setting('request.path',true)='/rpc/import_table_row' and exists(select from private.reader_identity where operational)",&[("receipts","actor_id,row_key,fingerprint","private.table_import_receipts","actor_id=auth.uid()","select,insert")])?;
    c.install("grant_edit_","current_setting('request.path',true)='/rpc/set_account_roles_checked' and (select roles from private.catalogue_actor)", &[
 ("profiles","id,active,luminovia_user_id","public.profiles","id=(select target from private.catalogue_actor)","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=(select target from private.catalogue_actor)","select,insert,delete"),
 ("memberships","user_id,organisation_id,removed_at","public.client_organisation_memberships","user_id=(select target from private.catalogue_actor)","select,insert,update(removed_at)"),
 ("companies","id","public.organisations","archived_at is null and ((select companies or courses from private.catalogue_actor) or exists(select from private.reader_grants where permission='finance.gross.read') or id in(select organisation_id from private.grant_edit_memberships where removed_at is null))","select,update(id)"),
 ("slots","claim_id,ends_at","public.assignment_sessions","released_at is null and claim_id in(select id from public.job_claims where lecturer_id=auth.uid() and status='confirmed')","select")
 ])?;
    c.install("grant_place_","current_setting('request.path',true)='/rpc/set_account_roles_checked' and (select roles and courses and id<>target from private.catalogue_actor) and (select enabled from private.reader_installation)", &[
 ("company","id","public.organisations","id::text=current_setting('luminovia.participant_org',true) and archived_at is null","select,update(id)"),
 ("options","id","private.course_classes","organisation_id in(select id from private.grant_place_company)","select,update(id)"),
 ("membership","organisation_id,user_id,version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id,class_id","private.company_participant_memberships","organisation_id in(select id from private.grant_place_company) and user_id=(select target from private.catalogue_actor)","select,insert,update(version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id,class_id)"),
 ("pending","id,status,requested_role,created_at","public.invitation_requests","id in(select invitation_id from private.grant_place_membership)","select"),
 ("links","id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at","private.company_participant_link_requests","organisation_id in(select id from private.grant_place_company) and target_user_id=(select target from private.catalogue_actor) and (requested_by=auth.uid() or id in(select link_request_id from private.grant_place_membership))","select,insert")
 ])?;
    c.install("takeover_write_","current_setting('request.path',true)='/rpc/set_takeover_exemption' and (select admin or owner from private.catalogue_actor)",&[
 ("profiles","id","public.profiles","id in(select id from private.takeover_people)","select,update(id)"),
 ("companies","id","public.organisations","id in(select id from private.takeover_companies)","select,update(id)"),
 ("people","lecturer_id","private.lecturer_takeover_exemptions","lecturer_id in(select id from private.takeover_people)","insert,delete,select"),
 ("orgs","organisation_id","private.organisation_takeover_exemptions","organisation_id in(select id from private.takeover_companies)","insert,delete,select")
 ])?;
    c.install("activation_","current_setting('request.path',true)='/rpc/set_user_active' and (select users and roles from private.catalogue_actor)",&[
 ("profile","id,active","public.profiles","id=(select target from private.catalogue_actor) and id<>auth.uid()","select,update(active)")
 ])?;
    c.install("catalogue_lock_","exists(select from private.catalogue_actor)",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('knowledge.category_saved','taxonomy.created','taxonomy.updated','taxonomy.archived','taxonomy.restored','training_block.module_qualification','account.api_token_issued','account.api_token_revoked','account.api_access_changed','account.roles_changed','company.participant_placement_saved','client.membership_added','user.activated','user.deactivated','assignment.takeover_exemption_changed','course.visibility.changed','catalogue.json.saved','qualification.expertise_selection_changed','account.profile_updated','organisation.saved','organisation.contact.saved','assignment.customer_visibility_changed','company.lms_activation','company.lms_delegation','company.premium.updated','company.premium.conflict','company.premium.unchanged')","insert"),
 ("receipts","actor_id,request_id,request_digest","private.course_catalogue_json_receipts","actor_id=auth.uid()","select,insert"),
 ])?;
    c.install("catalogue_org_","(select companies from private.catalogue_actor)",&[
 ("company","id,name,country,time_zone,industry,city,tags,archived_at","public.organisations","id=(select target from private.catalogue_actor)","select,insert,update(name,country,time_zone,industry,city,tags,archived_at)"),
 ("contacts","id,organisation_id,name,position,email,phone,notes,archived_at","public.organisation_contacts","organisation_id in(select id from private.catalogue_org_company)","select,insert,update(name,position,email,phone,notes,archived_at)"),
 ("notes","organisation_id,private_notes","public.organisation_private_details","organisation_id in(select id from private.catalogue_org_company)","select,insert,update(private_notes)"),
 ("policy","organisation_id,mode,lead_hours,revision","private.organisation_assignment_customer_policies","(select jobs from private.catalogue_actor) and organisation_id in(select id from private.catalogue_org_company where archived_at is null)","select,insert,update(mode,lead_hours,revision)"),
 ("history","actor_id,request_id,organisation_id,requested_enabled,expected_version,result","private.company_premium_commands","actor_id=auth.uid() and (select admin or management from private.catalogue_actor)","select,insert"),
 ("events","actor_id,organisation_id,request_id,previous_enabled,requested_enabled,previous_version,expected_version,result","private.company_premium_audit","actor_id=auth.uid() and organisation_id in(select id from private.catalogue_licence where staff)","insert")
 ])?;
    c.install("catalogue_lms_","exists(select from private.catalogue_actor)",&[
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("company","id","public.organisations","id in(select id from private.catalogue_licence)","select,update(id)"),
 ("membership","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id=(select target from private.catalogue_actor)","select,update(organisation_id)"),
 ("settings","organisation_id,enabled,activation,self_service,version,updated_by,updated_at,webhook_access_epoch","private.company_premium_settings","organisation_id in(select id from private.catalogue_licence)","select,insert(organisation_id),update(activation,version,updated_by,updated_at,webhook_access_epoch)"),
 ("entitled","organisation_id,enabled,version,self_service,updated_by,updated_at,webhook_access_epoch","private.company_premium_settings","organisation_id in(select id from private.catalogue_licence where staff)","select,update(enabled,self_service,version,updated_by,updated_at,webhook_access_epoch)")
 ])?;
    // The self-service path uses the operational account predicate, with
    // neither a caller-supplied target nor access to verification fields.
    let own = "current_user='authenticated' and current_setting('request.method',true)='POST'
        and current_setting('request.path',true)='/rpc/save_own_expertise'
        and exists(select from private.catalogue_actor where id=auth.uid())";
    c.install("own_expertise_",own,&[
        ("selected","topic_id","public.lecturer_topics","user_id=auth.uid()","select"),
        ("links","user_id,topic_id,verified","public.lecturer_topics",
            "user_id=auth.uid() and not verified and (valid_until is null or topic_id::text=current_setting('luminovia.deselect_topic',true))",
            "select,insert(user_id,topic_id),delete"),
    ])?;
    let deselect = format!("(
        (current_setting('request.path',true) in ('/rpc/course_catalogue_json_apply','/rpc/set_lecturer_expertise')
            and (select roles and verify from private.catalogue_actor)
            and exists(select from private.catalogue_people where active and id::text=current_setting('luminovia.deselect_user',true)))
        or ({own} and auth.uid()::text=current_setting('luminovia.deselect_user',true)))
        and not exists(select from public.lecturer_topics
            where user_id::text=current_setting('luminovia.deselect_user',true)
            and topic_id::text=current_setting('luminovia.deselect_topic',true))");
    c.install("deselect_",&deselect,&[
 ("state","user_id,topic_id,version,evidence_id","private.qualification_states","user_id::text=current_setting('luminovia.deselect_user',true) and topic_id::text=current_setting('luminovia.deselect_topic',true)","select,update(version,evidence_id)"),
 ("proof","id,user_id,topic_id,withdrawn_at","private.qualification_evidence","user_id::text=current_setting('luminovia.deselect_user',true) and topic_id::text=current_setting('luminovia.deselect_topic',true) and id in(select evidence_id from private.deselect_state)","select(id,withdrawn_at),update(withdrawn_at)"),
 ("events","user_id,topic_id,actor_id,action,version,evidence_id","private.qualification_events","user_id::text=current_setting('luminovia.deselect_user',true) and topic_id::text=current_setting('luminovia.deselect_topic',true) and actor_id=auth.uid() and action='deselect' and version in(select version from private.deselect_state)","insert(user_id,topic_id,actor_id,action,version,evidence_id)")
 ])?;
    c.install("catalogue_edit_","(select roles from private.catalogue_actor)",&[
 ("profiles","id,display_name,locale,time_zone","public.profiles","id=(select target from private.catalogue_actor) and id<>auth.uid() and (select users or verify from private.catalogue_actor)","select,update(display_name,locale,time_zone)"),
 ("topics","id","public.topics","archived_at is null and (select verify from private.catalogue_actor)","select,update(id)"),
 ("expertise","user_id,topic_id,verified","public.lecturer_topics","user_id in(select id from private.catalogue_people where active) and (select verify from private.catalogue_actor)","select,insert(user_id,topic_id),delete")
 ])
}
