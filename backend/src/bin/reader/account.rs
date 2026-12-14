//! Account projections separate the independent guest name editor from staff
//! preferences and exact document-version access.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "account_options",
        r#"select a.id,p.mode,
 exists(select from private.reader_roles where role in ('owner','admin')) privileged,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','admin','owner','management')) staff,
 exists(select from private.reader_roles where role='client') company,
 v.topics_version,v.topics_visible
 from private.reader_identity a cross join private.privileged_authenticator_policy p
 left join private.staff_contact_visibility v on v.user_id=a.id where p.singleton and a.operational"#,
    ),
    Projection::new(
        "account_pictures",
        r#"select p.id,v.id version_id,v.mime_type,v.size_bytes,a.updated_at
 from private.profile_people p left join public.profile_avatars a on a.user_id=p.id
 left join (public.document_versions v join public.documents d on d.id=v.document_id and d.kind='avatar' and d.scope='personal' and d.deleted_at is null)
 on v.id=a.document_version_id and d.owner_id=p.id and v.status='clean' and v.sha256 is not null where exists(select from private.account_options)"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("account_write_","current_setting('request.path',true)='/rpc/save_profile_display_name' and exists(select from private.reader_identity where operational or guest or participant)",&[
 ("name","id,display_name","public.profiles","id=auth.uid() and active","select,update(display_name)")
 ])?;
    c.install("account_write_","current_setting('request.path',true) in ('/rpc/save_profile_topic_preferences','/rpc/set_profile_avatar') and exists(select from private.reader_identity where operational)",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("topics","user_id,topics_visible,topics_version,updated_at","private.staff_contact_visibility","user_id=auth.uid()","select,insert(user_id),update(topics_visible,topics_version,updated_at)"),
 ("avatar","user_id,document_version_id,updated_at","public.profile_avatars","user_id=auth.uid()","select,insert(user_id,document_version_id),update(document_version_id,updated_at),delete"),
 ("doc","id","public.documents","owner_id=auth.uid() and uploaded_by=auth.uid() and scope='personal' and kind='avatar' and deleted_at is null","select,update(id)"),
 ("png","id,document_id,mime_type,size_bytes","public.document_versions","status='clean' and sha256 is not null and document_id in(select id from private.account_write_doc)","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id=auth.uid() and action in ('profile.avatar_removed','profile.avatar_selected')","insert")
 ])
}
