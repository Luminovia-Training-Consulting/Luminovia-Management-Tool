//! The read policy for archived threads and the reporter/moderator inbox
//! are deliberately independent. Reports can outlive a thread's visibility.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "forum_actor",
        r#"select a.id,
 exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer')) staff,
 exists(select from private.reader_grants where permission='forum.moderate') moderator,
 nullif(current_setting('luminovia.forum_thread',true),'')::uuid thread_key,
 nullif(current_setting('luminovia.forum_post',true),'')::uuid post_key,
 nullif(current_setting('luminovia.forum_report',true),'')::uuid report_key
 from private.reader_identity a where a.operational"#,
    ),
    Projection::new(
        "forum_visible",
        r#"select t.id,t.title,t.category_id,t.owner_id,t.locked,t.pinned,t.archived,t.accepted_post_id,t.created_at,t.updated_at,t.metadata_version
 from public.forum_threads t cross join private.forum_actor a
 where a.staff and (not t.archived or t.owner_id=a.id or a.moderator)"#,
    ),
    Projection::new(
        "forum_entries",
        r#"select p.id,p.thread_id,p.author_id,u.display_name author_name,p.content,p.content_text,p.created_at,p.edited_at,p.deleted_at,p.version
 from public.forum_posts p join private.forum_visible t on t.id=p.thread_id join public.profiles u on u.id=p.author_id"#,
    ),
    Projection::new(
        "forum_thread_facts",
        r#"select t.id,t.title,t.category_id,c.label_de category_label_de,c.label_en category_label_en,t.owner_id,u.display_name owner_name,
 t.locked,t.pinned,t.archived,t.accepted_post_id,
 exists(select from public.forum_subscriptions s where s.thread_id=t.id and s.user_id=auth.uid()) subscribed,t.created_at,t.updated_at
 from private.forum_visible t join public.knowledge_categories c on c.id=t.category_id join public.profiles u on u.id=t.owner_id"#,
    ),
    Projection::new(
        "forum_live_post_facts",
        r#"select p.thread_id from public.forum_posts p join private.forum_visible v on v.id=p.thread_id
 where p.deleted_at is null and current_setting('request.path',true) in('/rpc/forum_threads_list','/rpc/forum_thread')"#,
    ),
    Projection::new(
        "forum_cases",
        r#"select r.id,r.post_id,p.thread_id,r.reason,r.status,u.display_name reporter_name,r.created_at
 from public.forum_reports r join public.forum_posts p on p.id=r.post_id join public.profiles u on u.id=r.reporter_id
 cross join private.forum_actor a where a.staff and (r.reporter_id=a.id or a.moderator)"#,
    ),
    Projection::new(
        "forum_own_cases",
        r#"select r.id,r.post_id,r.created_at from public.forum_reports r join private.forum_actor a on a.staff and r.reporter_id=a.id
 where current_setting('request.path',true)='/rpc/report_forum_post'"#,
    ),
    Projection::new(
        "forum_own_posts",
        r#"select p.id,p.thread_id,p.client_id,p.request_hash,p.created_at from public.forum_posts p join private.forum_actor a on a.staff and p.author_id=a.id
 where current_setting('request.path',true) in ('/rpc/add_forum_post','/rpc/create_forum_thread')"#,
    ),
    Projection::new(
        "forum_own_revisions",
        r#"select r.created_at from public.forum_post_revisions r join private.forum_actor a on a.staff and r.editor_id=a.id
 where current_setting('request.path',true)='/rpc/edit_forum_post'"#,
    ),
    Projection::new(
        "forum_recipients",
        r#"select s.user_id,s.thread_id from public.forum_subscriptions s join public.profiles p on p.id=s.user_id and p.active
 join private.forum_visible t on t.id=s.thread_id join private.forum_actor a on a.thread_key=t.id
 where current_setting('request.path',true)='/rpc/add_forum_post' and s.user_id<>a.id and not t.locked and not t.archived"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("forum_lock_","exists(select from private.forum_actor where staff) and current_setting('request.path',true) in ('/rpc/create_forum_thread','/rpc/add_forum_post','/rpc/edit_forum_post','/rpc/delete_forum_post','/rpc/accept_forum_answer','/rpc/edit_forum_thread_metadata')",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("category","id","public.knowledge_categories","kind='forum' and not archived","select,update(id)"),
 ("thread","id,owner_id,locked,archived,category_id,metadata_version,accepted_post_id","public.forum_threads","id=(select thread_key from private.forum_actor) and (not archived or owner_id=auth.uid() or (select moderator from private.forum_actor))","select,update(id)"),
 ("post","id,author_id,version,content,deleted_at","public.forum_posts","id=(select post_key from private.forum_actor) and thread_id=(select thread_key from private.forum_actor) and thread_id in (select id from private.forum_visible) and (author_id=auth.uid() or (select moderator from private.forum_actor))","select,update(id)")
 ])?;
    c.install("forum_new_","exists(select from private.forum_actor where staff)",&[
 ("thread","id,title,category_id,owner_id","public.forum_threads","current_setting('request.path',true)='/rpc/create_forum_thread' and owner_id=auth.uid()","insert(title,category_id,owner_id),select(id)"),
 ("post","id,thread_id,author_id,client_id,content,content_text,request_hash","public.forum_posts","current_setting('request.path',true) in ('/rpc/create_forum_thread','/rpc/add_forum_post') and author_id=auth.uid() and thread_id=(select thread_key from private.forum_actor) and thread_id in (select id from private.forum_visible where not archived and not locked)","insert(thread_id,author_id,client_id,content,content_text,request_hash),select(id)"),
 ("report","id,post_id,reporter_id,reason","public.forum_reports","current_setting('request.path',true)='/rpc/report_forum_post' and reporter_id=auth.uid() and post_id=(select post_key from private.forum_actor) and post_id in (select id from private.forum_entries where deleted_at is null)","insert(post_id,reporter_id,reason),select(id)"),
 ("revision","post_id,version,editor_id,previous_content","public.forum_post_revisions","current_setting('request.path',true) in ('/rpc/edit_forum_post','/rpc/delete_forum_post') and editor_id=auth.uid() and post_id=(select post_key from private.forum_actor) and post_id in (select id from private.forum_lock_post)","insert"),
 ("notice","user_id,kind,resource_id,created_at,read_at,id","public.notifications","current_setting('request.path',true)='/rpc/add_forum_post' and kind='forum_reply' and (user_id,resource_id) in (select user_id,thread_id from private.forum_recipients)","insert(user_id,kind,resource_id),select(user_id,kind,resource_id,id,created_at),update(created_at,read_at)")
 ])?;
    c.install("forum_self_","exists(select from private.forum_actor where staff) and current_setting('request.path',true) in ('/rpc/create_forum_thread','/rpc/subscribe_forum_thread')",&[
 ("subscription","thread_id,user_id","public.forum_subscriptions","user_id=auth.uid() and thread_id=(select thread_key from private.forum_actor) and thread_id in (select id from private.forum_visible)","select,insert,delete")
 ])?;
    c.install("forum_edit_","exists(select from private.forum_actor where staff)",&[
 ("metadata","title,category_id,metadata_version,updated_at","public.forum_threads","current_setting('request.path',true)='/rpc/edit_forum_thread_metadata' and id=(select thread_key from private.forum_actor) and ((owner_id=auth.uid() and not locked and not archived) or (select moderator from private.forum_actor))","select(metadata_version),update(title,category_id,metadata_version,updated_at)"),
 ("post","content,content_text,version,edited_at","public.forum_posts","current_setting('request.path',true)='/rpc/edit_forum_post' and id=(select post_key from private.forum_actor) and author_id=auth.uid() and deleted_at is null and thread_id=(select thread_key from private.forum_actor) and thread_id in (select id from private.forum_visible where not archived and not locked)","select(version),update(content,content_text,version,edited_at)"),
 ("tombstone","content,content_text,version,deleted_at","public.forum_posts","current_setting('request.path',true)='/rpc/delete_forum_post' and id=(select post_key from private.forum_actor) and thread_id=(select thread_key from private.forum_actor) and ((author_id=auth.uid() and thread_id in (select id from private.forum_visible where not archived and not locked)) or (select moderator from private.forum_actor))","select(version),update(content,content_text,version,deleted_at)"),
 ("activity","updated_at","public.forum_threads","current_setting('request.path',true) in ('/rpc/add_forum_post','/rpc/edit_forum_post') and id=(select thread_key from private.forum_actor) and not locked and not archived","update(updated_at)"),
 ("cleanup","accepted_post_id,updated_at","public.forum_threads","current_setting('request.path',true)='/rpc/delete_forum_post' and id=(select thread_key from private.forum_actor) and ((not archived and not locked) or (select moderator from private.forum_actor))","update(accepted_post_id,updated_at)")
 ])?;
    c.install("forum_select_","current_setting('request.path',true)='/rpc/accept_forum_answer' and exists(select from private.forum_actor where staff)",&[
 ("answer","accepted_post_id,updated_at","public.forum_threads","id=(select thread_key from private.forum_actor) and (owner_id=auth.uid() or (select moderator from private.forum_actor))","update(accepted_post_id,updated_at)")
 ])?;
    c.install("forum_moderate_","exists(select from private.forum_actor where moderator)",&[
 ("thread","locked,pinned,archived,updated_at","public.forum_threads","current_setting('request.path',true)='/rpc/moderate_forum_thread' and id=(select thread_key from private.forum_actor)","select,update(locked,pinned,archived,updated_at)"),
 ("report","id,status,handled_by","public.forum_reports","current_setting('request.path',true)='/rpc/resolve_forum_report' and id=(select report_key from private.forum_actor)","select(id),update(status,handled_by)")
 ])?;
    c.install("forum_log_","actor_id=auth.uid() and exists(select from private.forum_actor where staff or moderator)",&[
 ("events","actor_id,action,resource_id,details","public.audit_events",r#"(current_setting('request.path',true),action,resource_id) in (
 ('/rpc/accept_forum_answer','forum.answer_selected',(select thread_key from private.forum_actor)),
 ('/rpc/edit_forum_thread_metadata','forum.thread_metadata_updated',(select thread_key from private.forum_actor)),
 ('/rpc/delete_forum_post','forum.post_deleted',(select post_key from private.forum_actor)),
 ('/rpc/resolve_forum_report','forum.report_reviewed',(select report_key from private.forum_actor)),
 ('/rpc/moderate_forum_thread','forum.thread_moderated',(select thread_key from private.forum_actor)))"#,"insert")
 ])
}
