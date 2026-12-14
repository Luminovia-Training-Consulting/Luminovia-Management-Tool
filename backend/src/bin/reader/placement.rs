use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "placement_scope",
        r#"select s.id,s.organisation_id,s.manager,s.client,s.learner,i.edition,i.expires_at,
 exists(select from private.reader_customer_runs v where v.id=s.id) disclosed
 from private.delivery_scope s join public.organisations o on o.id=s.organisation_id and o.archived_at is null
 cross join private.reader_installation i where (s.manager or s.client or s.learner or s.teacher)
 and (i.edition<>'internal' or i.enabled) and not exists(select from private.reader_fenced_runs f where f.id=s.id)"#,
    ),
    Projection::new(
        "placement_current",
        r#"select s.id,a.version,c.id class_id,c.name
 from private.placement_scope s join private.course_class_assignments a on a.course_id=s.id and a.organisation_id=s.organisation_id
 left join private.course_classes c on c.id=a.class_id and c.organisation_id=s.organisation_id and (s.manager or s.client or s.learner or s.disclosed)"#,
    ),
    Projection::new(
        "placement_classes",
        r#"select c.id,c.name,c.organisation_id from private.course_classes c
 where exists(select from private.placement_scope s where s.organisation_id=c.organisation_id and (s.manager or s.client))"#,
    ),
    Projection::new(
        "placement_peers",
        r#"select a.class_id,a.organisation_id,r.id,t.title
 from private.course_class_assignments a join public.course_runs r on r.id=a.course_id and r.organisation_id=a.organisation_id and r.archived_at is null
 join public.course_templates t on t.id=r.template_id join private.placement_classes c on c.id=a.class_id and c.organisation_id=a.organisation_id"#,
    ),
    Projection::new(
        "placement_target",
        r#"select id,organisation_id from private.placement_scope where (manager or client) and id::text=current_setting('luminovia.placement_id',true)"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("placement_write_","current_setting('request.path',true)='/rpc/set_course_class' and exists(select from private.placement_target)",&[
 ("identity","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("run","id","public.course_runs","id=(select id from private.placement_target)","select,update(id)"),
 ("company","id","public.organisations","id=(select organisation_id from private.placement_target)","select,update(id)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("member","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.placement_target) and removed_at is null","select,update(organisation_id)"),
 ("classes","id,organisation_id,name","private.course_classes","organisation_id=(select organisation_id from private.placement_target)","select,insert(organisation_id,name),update(id)"),
 ("assignment","course_id,organisation_id,class_id,version","private.course_class_assignments","course_id=(select id from private.placement_target) and organisation_id=(select organisation_id from private.placement_target) and (class_id is null or class_id in(select id from private.placement_classes where organisation_id=course_class_assignments.organisation_id))","select,insert,update(class_id,version)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id=(select id from private.placement_target) and action='course.class.changed'","insert")
 ])
}
