//! Evidence reads expose only the current shared certificate. The private
//! certificate picker always belongs to the signed-in instructor.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "skill_people",
        r#"select p.id,p.id=auth.uid() own,a.verify from public.profiles p cross join
 (select exists(select from private.reader_grants where permission='qualifications.verify') verify) a
 where (select operational from private.reader_identity) and (p.id=auth.uid() or a.verify) and p.active
 and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "skill_choices",
        r#"select t.user_id,t.topic_id,t.verified,t.valid_until,s.version from public.lecturer_topics t
 join private.skill_people p on p.id=t.user_id left join private.qualification_states s using(user_id,topic_id)"#,
    ),
    Projection::new(
        "skill_documents",
        r#"select v.id,v.document_id,v.original_name,v.sha256,v.version,v.created_at from public.documents d
 join public.document_versions v on v.document_id=d.id join private.skill_people p on p.id=d.owner_id and p.own
 where d.scope='personal' and d.kind='certificate' and d.deleted_at is null and v.status='clean' and v.sha256 is not null"#,
    ),
    Projection::new(
        "skill_proofs",
        r#"select s.user_id,s.topic_id,e.id,e.created_at,v.id version_id,v.document_id,v.original_name,e.sha256
 from private.qualification_states s join private.skill_people p on p.id=s.user_id
 join private.qualification_evidence e on e.id=s.evidence_id and e.user_id=s.user_id and e.topic_id=s.topic_id
 join public.document_versions v on v.id=e.document_version_id join public.documents d on d.id=v.document_id
 where e.withdrawn_at is null and d.deleted_at is null and d.owner_id=s.user_id and d.kind='certificate' and d.scope='personal' and v.status='clean' and v.sha256=e.sha256"#,
    ),
    Projection::new(
        "skill_log",
        r#"select e.id,e.user_id,e.topic_id,e.action,e.version,e.evidence_id,e.verified,e.valid_until,e.basis,e.created_at,a.display_name actor_name
 from private.qualification_events e join private.skill_people p on p.id=e.user_id left join public.profiles a on a.id=e.actor_id"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("skill_write_","current_setting('request.path',true) in ('/rpc/save_qualification_evidence','/rpc/verify_lecturer_topic','/rpc/attest_qualification') and exists(select from private.skill_people where id::text=current_setting('luminovia.catalogue_id',true) and ((own and current_setting('request.path',true)='/rpc/save_qualification_evidence') or (verify and current_setting('request.path',true)<>'/rpc/save_qualification_evidence')))",&[
 ("profiles","id","public.profiles","active and (id=auth.uid() or id::text=current_setting('luminovia.catalogue_id',true))","select,update(id)"),
 ("requests","actor_id,request_id,request_hash","private.qualification_requests","actor_id=auth.uid()","select,insert"),
 ("events","actor_id,user_id,topic_id,action,version,evidence_id,verified,valid_until,basis,created_at","private.qualification_events","actor_id=auth.uid()","select,insert(actor_id,user_id,topic_id,action,version,evidence_id,verified,valid_until,basis)"),
 ("topics","user_id,topic_id,verified,valid_until","public.lecturer_topics","user_id::text=current_setting('luminovia.catalogue_id',true)","select,update(verified,valid_until)"),
 ("state","user_id,topic_id,version,evidence_id","private.qualification_states","user_id::text=current_setting('luminovia.catalogue_id',true)","select,insert(user_id,topic_id),update(version,evidence_id)"),
 ("proof","id,user_id,topic_id,document_version_id,sha256,withdrawn_at","private.qualification_evidence","user_id=auth.uid() and user_id::text=current_setting('luminovia.catalogue_id',true)","select,insert(user_id,topic_id,document_version_id,sha256),update(withdrawn_at)"),
 ("doc","id","public.documents","owner_id::text=current_setting('luminovia.catalogue_id',true) and scope='personal' and kind='certificate' and deleted_at is null and (owner_id=auth.uid() or id in(select document_id from private.skill_proofs where user_id=owner_id))","select,update(id)"),
 ("clean","id,document_id,sha256","public.document_versions","status='clean' and sha256 is not null and id in(select id from private.skill_documents)","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='qualification.attested' and resource_id::text=current_setting('luminovia.catalogue_id',true)","insert")
 ])
}
