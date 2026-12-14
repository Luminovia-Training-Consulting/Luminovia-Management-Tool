//! Intake rows are tied to the active installation release and the exact
//! metadata target. Only a retry by its uploader can recover a storage path.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "academy_upload_scope",
        r#"with request as (
 select a.id actor,a.operational,a.participant,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.academy_upload_target',true),'')::uuid target
 from private.reader_identity a where a.operational or a.participant
 ), selected as (
 select c.id,c.organisation_id,c.installed_release,c.edition='internal' internal,c.premium,c.manager,c.teacher,c.client,c.learner,
 k.route,k.actor,k.operational,k.participant,s.id session_id,r.id room_id,
 exists(select from private.course_exam_settings e where e.run_id=c.id and e.required) exam,
 c.client and not exists(select from private.reader_roles where role in ('management','lecturer','senior_lecturer')) exam_client
 from request k
 left join public.chat_rooms r on r.id=k.target and r.kind='participant_course' and k.route in ('/rpc/course_chat_upload_status','/rpc/reserve_academy_course_chat_file')
 left join public.course_sessions s on s.id=k.target and k.route in ('/rpc/academy_attendance_upload_status','/rpc/reserve_academy_attendance_pdf')
 join private.learning_file_context c on c.id=case
 when k.route in ('/rpc/course_chat_upload_status','/rpc/reserve_academy_course_chat_file') then r.course_run_id
 when k.route in ('/rpc/academy_attendance_upload_status','/rpc/reserve_academy_attendance_pdf') then s.course_run_id
 when k.route in ('/rpc/academy_course_material_status','/rpc/reserve_academy_course_material','/rpc/reserve_academy_student_exam_pdf','/rpc/reserve_academy_answer_key_pdf') then k.target end
 where c.writable and (c.edition<>'internal' or k.route='/rpc/course_chat_upload_status')
 )
 select a.id,a.organisation_id,a.installed_release,a.internal,a.session_id,a.room_id,a.route,x.purpose
 from selected a cross join (values('material'),('student_exam'),('exam_staff'),('attendance_evidence'),('course_chat')) x(purpose)
 where (x.purpose='material' and a.route in ('/rpc/academy_course_material_status','/rpc/reserve_academy_course_material') and a.operational and (a.manager or a.teacher or a.client))
 or (x.purpose in ('student_exam','exam_staff') and a.operational and a.exam
 and (a.route='/rpc/academy_course_material_status' or (a.premium and ((x.purpose='student_exam' and a.route='/rpc/reserve_academy_student_exam_pdf')
 or (x.purpose='exam_staff' and a.route='/rpc/reserve_academy_answer_key_pdf'))))
 and (a.manager or a.teacher or (a.exam_client and x.purpose='student_exam')))
 or (x.purpose='attendance_evidence' and a.operational and a.session_id is not null and (a.manager or a.teacher or a.exam_client)
 and (a.premium or a.route='/rpc/academy_attendance_upload_status'))
 or (x.purpose='course_chat' and a.premium and a.room_id is not null
 and exists(select from public.chat_members m where m.room_id=a.room_id and m.user_id=a.actor and m.removed_at is null)
 and (a.manager or a.teacher or (a.internal and a.client)
 or (a.learner and ((a.internal and a.participant) or (not a.internal and exists(select from auth.users u where u.id=a.actor and u.email_confirmed_at is not null))))))"#,
    ),
    Projection::new(
        "academy_upload_status",
        r#"select d.owner_id,d.uploaded_by,d.scope,d.kind,d.room_id,d.job_id,d.original_name,d.mime_type,d.size_bytes,d.status,d.created_at,
 v.sha256,a.internal,a.purpose,v.status version_status,x.expected_sha256,v.mime_type version_mime
 from private.academy_upload_scope a join public.documents d on d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and d.deleted_at is null
 and d.id::text=current_setting('luminovia.academy_upload_doc',true)
 join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id and v.version=1 and v.id::text=current_setting('luminovia.academy_upload_version',true)
 left join private.academy_course_material_intake x on not a.internal and x.version_id=v.id and x.run_id=a.id and x.release_commit=a.installed_release and x.purpose=a.purpose
 and (a.room_id is null or x.room_id=a.room_id) and (a.session_id is null or x.session_id=a.session_id)
 where a.route in ('/rpc/course_chat_upload_status','/rpc/academy_attendance_upload_status','/rpc/academy_course_material_status')
 and (a.internal or (x.version_id is not null and v.uploaded_by=auth.uid()))
 and ((a.room_id is not null and d.room_id=a.room_id and d.scope='room' and d.kind='chat' and d.message_only)
 or (a.room_id is null and d.scope='personal' and d.kind='material'))
 and not exists(select from private.learning_file_fences f where f.id=d.id)"#,
    ),
    Projection::new(
        "academy_upload_prior",
        r#"select v.id version_id,v.document_id,x.run_id,x.release_commit,x.expected_sha256,x.purpose,x.session_id,x.room_id,
 d.id is not null available,v.version::int,v.original_name,v.mime_type,v.size_bytes,case when d.id is not null and x.version_id is not null then v.object_path end object_path,
 v.status,v.sha256,d.room_id document_room,d.kind,d.scope,d.message_only,d.current_version_id=v.id current_version
 from private.academy_upload_scope a join public.document_versions v on v.uploaded_by=auth.uid() and v.client_id::text=current_setting('luminovia.academy_upload_client',true)
 left join public.documents d on d.id=v.document_id and d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and d.deleted_at is null and d.job_id is null
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 left join private.academy_course_material_intake x on x.version_id=v.id and x.run_id=a.id and x.purpose=a.purpose and x.release_commit=a.installed_release
 and x.room_id is not distinct from a.room_id and x.session_id is not distinct from a.session_id
 where not a.internal and a.route in ('/rpc/reserve_academy_course_chat_file','/rpc/reserve_academy_attendance_pdf','/rpc/reserve_academy_course_material',
 '/rpc/reserve_academy_student_exam_pdf','/rpc/reserve_academy_answer_key_pdf')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("academy_upload_lock_","exists(select from private.academy_actor where statement_timestamp()<expires_at) and current_setting('request.path',true) in
 ('/rpc/reserve_academy_course_chat_file','/rpc/reserve_academy_attendance_pdf','/rpc/reserve_academy_course_material','/rpc/reserve_academy_student_exam_pdf','/rpc/reserve_academy_answer_key_pdf','/rpc/check_academy_logo_write','/rpc/check_academy_pwa_icon_write')",&[
 ("installation","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("logo","version","private.academy_public_logo","singleton and current_setting('request.path',true)='/rpc/check_academy_logo_write' and (select admin from private.academy_actor)","select"),
 ("icon","version","private.academy_pwa_icon","singleton and current_setting('request.path',true)='/rpc/check_academy_pwa_icon_write' and (select admin from private.academy_actor)","select")
 ])?;
    c.install("academy_upload_lock_","exists(select from private.academy_upload_scope where not internal and route in
 ('/rpc/reserve_academy_course_chat_file','/rpc/reserve_academy_attendance_pdf','/rpc/reserve_academy_course_material','/rpc/reserve_academy_student_exam_pdf','/rpc/reserve_academy_answer_key_pdf'))",&[
 ("course","id","public.course_runs","id in(select id from private.academy_upload_scope)","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.academy_upload_scope)","select,update(id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id in(select organisation_id from private.academy_upload_scope)","select,update(user_id)"),
 ("session","id","public.course_sessions","id in(select session_id from private.academy_upload_scope)","select,update(id)"),
 ("participant","user_id","private.company_participant_memberships","user_id=auth.uid() and status='active' and organisation_id in(select organisation_id from private.academy_upload_scope where room_id is not null)","select,update(user_id)"),
 ("enrolment","user_id","public.course_enrolments","user_id=auth.uid() and status in ('enrolled','completed') and course_run_id in(select id from private.academy_upload_scope where room_id is not null)","select,update(user_id)"),
 ("room","id","public.chat_rooms","id in(select room_id from private.academy_upload_scope)","select,update(id)"),
 ("member","user_id","public.chat_members","room_id in(select room_id from private.academy_upload_scope) and user_id=auth.uid() and removed_at is null","select,update(user_id)"),
 ("intake","version_id,run_id,release_commit,expected_sha256,purpose,session_id,room_id","private.academy_course_material_intake",
 "exists(select from private.academy_upload_scope a join public.document_versions v on v.uploaded_by=auth.uid() and v.client_id::text=current_setting('luminovia.academy_upload_client',true)
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and d.deleted_at is null
 where a.id=academy_course_material_intake.run_id and a.installed_release=academy_course_material_intake.release_commit and a.purpose=academy_course_material_intake.purpose
 and a.session_id is not distinct from academy_course_material_intake.session_id and a.room_id is not distinct from academy_course_material_intake.room_id and v.id=academy_course_material_intake.version_id)","insert")
 ])
}
