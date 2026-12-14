use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "class_premium",
        r#"select o.id,o.name,p.enabled,p.version,p.updated_at from public.organisations o
 left join private.company_premium_settings p on p.organisation_id=o.id where (select companies from private.catalogue_actor)"#,
    ),
    Projection::new(
        "class_organisations",
        r#"select o.id,i.edition,i.enabled,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission in ('jobs.manage','organisations.manage')) staff,
 exists(select from private.dashboard_memberships m where m.organisation_id=o.id) member,
 not exists(select from private.dashboard_memberships m where m.organisation_id<>o.id) single_company
 from public.organisations o cross join private.reader_installation i where o.archived_at is null and (select operational from private.reader_identity)
 and (exists(select from private.reader_grants where permission in ('jobs.manage','organisations.manage','courses.manage'))
 or exists(select from private.dashboard_memberships where organisation_id=o.id))"#,
    ),
    Projection::new(
        "class_directory",
        r#"select id,enabled,staff from private.class_organisations where edition='internal' and (staff or (member and single_company))"#,
    ),
    Projection::new(
        "class_entries",
        r#"select c.id,c.name,c.meeting_url,c.organisation_id from private.course_classes c
 join private.class_directory d on d.id=c.organisation_id and d.enabled"#,
    ),
    Projection::new(
        "class_series",
        r#"select c.id,c.name,c.organisation_id from private.course_classes c join private.class_organisations o on o.id=c.organisation_id
 where (o.edition<>'internal' and o.courses) or (o.enabled and o.edition='internal' and (o.courses or (o.member and o.single_company)))"#,
    ),
    Projection::new(
        "class_contacts",
        r#"select c.id,c.organisation_id,c.name,c.email,c.phone from public.organisation_contacts c
 join private.class_directory d on d.id=c.organisation_id where c.archived_at is null"#,
    ),
    Projection::new(
        "class_defaults",
        r#"select s.organisation_id,s.contact_id from private.company_dispatch_settings s join private.class_directory d on d.id=s.organisation_id"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("class_write_","current_setting('request.path',true) in ('/rpc/add_company_class_note','/rpc/save_company_dispatch_class','/rpc/save_company_dispatch_settings') and exists(select from private.class_directory d where d.id=(select target from private.catalogue_actor) and (d.enabled or current_setting('request.path',true)='/rpc/save_company_dispatch_settings'))",&[
 ("company","id","public.organisations","id=(select target from private.catalogue_actor) and archived_at is null","select,update(id)"),
 ("classes","id,organisation_id,name,meeting_url","private.course_classes","organisation_id=(select target from private.catalogue_actor)","select,insert(organisation_id,name,meeting_url),update(name,meeting_url)"),
 ("contacts","id,organisation_id,name,email,phone,archived_at","public.organisation_contacts","organisation_id=(select target from private.catalogue_actor) and archived_at is null","select,insert(organisation_id,name,email,phone),update(id)"),
 ("defaults","organisation_id,contact_id","private.company_dispatch_settings","organisation_id=(select target from private.catalogue_actor)","select,insert,update(contact_id)"),
 ("notes","id,class_id,organisation_id,author_id,request_id,comment","private.company_class_notes","organisation_id=(select target from private.catalogue_actor) and author_id=auth.uid() and class_id in(select id from private.class_entries where organisation_id=(select target from private.catalogue_actor))","select,insert(class_id,organisation_id,author_id,request_id,comment)")
 ])
}
